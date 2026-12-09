// ---------------------------------------------------------------------------
// Front-end reporting
// ---------------------------------------------------------------------------

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use pl_lexer::Span;

use crate::project::{find_project, missing_project};
use crate::{looks_like_source, usage};

pub(crate) fn run_lex(path: &str) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: failed to read `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    match pl_lexer::tokenize(&src) {
        Ok(tokens) => {
            for token in tokens {
                println!(
                    "{:>4}..{:<4} {:?}",
                    token.span.start, token.span.end, token.kind
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            print_diagnostic(path, &src, error.code.as_str(), &error.message, error.span);
            ExitCode::FAILURE
        }
    }
}

pub(crate) fn run_parse(path: &str) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: failed to read `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    let (program, errors) = pl_parser::parse_source_all(&src);
    if let Some(program) = program {
        println!("{program:#?}");
    }
    for error in &errors {
        print_diagnostic(path, &src, error.code.as_str(), &error.message, error.span);
    }
    if errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub(crate) fn run_check_command(args: &[String]) -> ExitCode {
    if let Some(first) = args.first() {
        if looks_like_source(first) {
            let show_effects = args[1..].iter().any(|arg| arg == "--effects");
            return run_check_path(Path::new(first), show_effects);
        }
    }

    let project = match find_project() {
        Ok(Some(project)) => project,
        Ok(None) => return missing_project(),
        Err(code) => return code,
    };
    let mut show_effects = false;
    for arg in args {
        match arg.as_str() {
            "--effects" => show_effects = true,
            "--help" | "-h" => {
                print_check_usage();
                return ExitCode::SUCCESS;
            }
            other => return usage(&format!("unknown check argument: `{other}`")),
        }
    }
    run_check_path(&project.entry_path(), show_effects)
}

pub(crate) fn run_check_path(path: &Path, show_effects: bool) -> ExitCode {
    let label = path.display().to_string();
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: failed to read `{label}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    let program = match parse_or_report(&label, &src) {
        Ok(program) => program,
        Err(()) => return ExitCode::FAILURE,
    };

    let report = pl_types::check_all(&program);
    if print_type_report(&label, &src, &report) {
        return ExitCode::FAILURE;
    }
    let output = report.output;
    println!("check ok: {} functions", output.functions.len());
    for function in &output.functions {
        println!("  {}: {}", function.name, function.signature);
        if show_effects {
            println!("    effect: {}", function.effect);
        }
    }
    ExitCode::SUCCESS
}

fn print_check_usage() {
    eprintln!("usage: skn check [file.kn] [--effects]");
    eprintln!();
    eprintln!("With no file, type-check the current project entry.");
}

pub(crate) struct LineInfo<'a> {
    pub(crate) line: usize,
    pub(crate) column: usize,
    start: usize,
    end: usize,
    text: &'a str,
}

pub(crate) fn line_info(src: &str, offset: usize) -> LineInfo<'_> {
    let offset = offset.min(src.len());
    let start = src[..offset]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let line = src[..offset].bytes().filter(|&byte| byte == b'\n').count() + 1;
    let end = src[start..]
        .find('\n')
        .map(|index| start + index)
        .unwrap_or(src.len());
    let text = &src[start..end];
    let prefix = &src[start..offset.min(end)];
    let column = display_width(prefix) + 1;
    LineInfo {
        line,
        column,
        start,
        end,
        text,
    }
}

fn expand_tabs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\t' {
            out.push_str("    ");
        } else {
            out.push(ch);
        }
    }
    out
}

fn display_width(text: &str) -> usize {
    text.chars().map(|ch| if ch == '\t' { 4 } else { 1 }).sum()
}

pub(crate) fn parse_or_report(path: &str, src: &str) -> Result<pl_ast::Program, ()> {
    let (program, errors) = pl_parser::parse_source_all(src);
    for error in &errors {
        print_diagnostic(path, src, error.code.as_str(), &error.message, error.span);
    }
    if errors.is_empty() {
        program.ok_or(())
    } else {
        Err(())
    }
}

pub(crate) fn print_type_report(path: &str, src: &str, report: &pl_types::CheckReport) -> bool {
    for error in &report.errors {
        print_diagnostic(path, src, error.code.as_str(), &error.message, error.span);
    }
    !report.errors.is_empty()
}

pub(crate) fn print_diagnostic(path: &str, src: &str, code: &str, message: &str, span: Span) {
    let info = line_info(src, span.start);
    let display = expand_tabs(info.text);
    let prefix = &src[info.start..span.start.min(info.end)];
    let padding = display_width(prefix);
    let underline_start = span.start.clamp(info.start, info.end);
    let underline_end = span.end.clamp(underline_start, info.end);
    let underline = display_width(&src[underline_start..underline_end]).max(1);
    let truncated = span.end > info.end;
    let gutter = info.line.to_string().len().max(2);
    let blank = " ".repeat(gutter);

    eprintln!("error[{code}]: {message}");
    eprintln!(" --> {path}:{}:{}", info.line, info.column);
    eprintln!("{blank} |");
    eprintln!("{:>gutter$} | {display}", info.line, gutter = gutter);
    eprintln!(
        "{blank} | {}{}{}",
        " ".repeat(padding),
        "^".repeat(underline),
        if truncated { "..." } else { "" }
    );
}

pub(crate) fn print_runtime_error(
    path: &str,
    src: &str,
    message: &str,
    trace: &[pl_interp::TraceFrame],
) {
    eprintln!("runtime error[SKN0200]: {message}");
    if trace.is_empty() {
        return;
    }
    eprintln!("call stack:");
    for frame in trace {
        let info = line_info(src, frame.span.start);
        eprintln!(
            "  at {} ({}:{}:{})",
            frame.function, path, info.line, info.column
        );
    }
}

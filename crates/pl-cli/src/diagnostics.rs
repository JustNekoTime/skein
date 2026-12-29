// ---------------------------------------------------------------------------
// Front-end reporting
// ---------------------------------------------------------------------------

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use pl_diagnostics::Diagnostic;
use pl_lexer::Span;

use crate::project::{find_project, missing_project};
use crate::{looks_like_source, usage};

/// How `skn check` renders diagnostics and success output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutputFormat {
    /// Human-readable multi-line diagnostics (the default).
    Human,
    /// One `path:line:column: CODE: message` line per diagnostic.
    Short,
    /// One compact JSON object on stdout.
    Json,
}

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
    let mut path: Option<String> = None;
    let mut show_effects = false;
    let mut format = OutputFormat::Human;
    let mut quiet = false;
    let mut unknown: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "--effects" => show_effects = true,
            "--short" => format = OutputFormat::Short,
            "--json" => format = OutputFormat::Json,
            "--quiet" | "-q" => quiet = true,
            "--help" | "-h" => {
                print_check_usage();
                return ExitCode::SUCCESS;
            }
            other if other.starts_with('-') => {
                unknown = Some(other.to_string());
            }
            other if path.is_none() && looks_like_source(other) => {
                path = Some(other.to_string());
            }
            other => {
                unknown = Some(other.to_string());
            }
        }
    }

    if let Some(path) = path {
        if let Some(argument) = unknown {
            return usage(&format!("unknown check argument: `{argument}`"));
        }
        return run_check_path(Path::new(&path), show_effects, format, quiet);
    }

    let project = match find_project() {
        Ok(Some(project)) => project,
        Ok(None) => return missing_project(),
        Err(code) => return code,
    };
    if let Some(argument) = unknown {
        return usage(&format!("unknown check argument: `{argument}`"));
    }
    run_check_path(&project.entry_path(), show_effects, format, quiet)
}

pub(crate) fn run_check_path(
    path: &Path,
    show_effects: bool,
    format: OutputFormat,
    quiet: bool,
) -> ExitCode {
    let label = path.display().to_string();
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: failed to read `{label}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    let (program, parse_errors) = pl_parser::parse_source_all(&src);
    if !parse_errors.is_empty() {
        emit_check_diagnostics(&label, &src, &parse_errors, format);
        return ExitCode::FAILURE;
    }
    let Some(program) = program else {
        return ExitCode::FAILURE;
    };

    let report = pl_types::check_all(&program);
    if !report.errors.is_empty() {
        emit_check_diagnostics(&label, &src, &report.errors, format);
        return ExitCode::FAILURE;
    }
    let output = report.output;
    match format {
        OutputFormat::Json => {
            println!(
                "{}",
                check_json(&label, &src, &output.functions, &[], show_effects)
            );
        }
        OutputFormat::Human => {
            if !quiet {
                println!("check ok: {} functions", output.functions.len());
                for function in &output.functions {
                    println!("  {}: {}", function.name, function.signature);
                    if show_effects {
                        println!("    effect: {}", function.effect);
                    }
                }
            }
        }
        OutputFormat::Short => {
            if !quiet {
                println!("check ok: {} functions", output.functions.len());
                if show_effects {
                    for function in &output.functions {
                        println!(
                            "  {}: {} | {}",
                            function.name, function.signature, function.effect
                        );
                    }
                }
            }
        }
    }
    ExitCode::SUCCESS
}

fn emit_check_diagnostics(path: &str, src: &str, errors: &[Diagnostic], format: OutputFormat) {
    match format {
        OutputFormat::Human => {
            for error in errors {
                print_diagnostic(path, src, error.code.as_str(), &error.message, error.span);
            }
        }
        OutputFormat::Short => {
            for error in errors {
                print_diagnostic_short(path, src, error.code.as_str(), &error.message, error.span);
            }
        }
        OutputFormat::Json => {
            println!("{}", check_json(path, src, &[], errors, false));
        }
    }
}

fn print_diagnostic_short(path: &str, src: &str, code: &str, message: &str, span: Span) {
    let info = line_info(src, span.start);
    let message = message.replace('\n', " ");
    eprintln!("{path}:{}:{}: {code}: {message}", info.line, info.column);
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out
}

fn check_json(
    path: &str,
    src: &str,
    functions: &[pl_types::CheckedFunction],
    errors: &[Diagnostic],
    show_effects: bool,
) -> String {
    let mut out = String::new();
    out.push_str("{\"ok\":");
    out.push_str(if errors.is_empty() { "true" } else { "false" });
    out.push_str(",\"path\":\"");
    out.push_str(&json_escape(path));
    out.push_str("\",\"diagnostics\":[");
    for (index, error) in errors.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let info = line_info(src, error.span.start);
        let end = line_info(src, error.span.end);
        out.push_str("{\"code\":\"");
        out.push_str(error.code.as_str());
        out.push_str("\",\"message\":\"");
        out.push_str(&json_escape(&error.message));
        out.push_str(&format!(
            "\",\"line\":{},\"column\":{},\"end_line\":{},\"end_column\":{}}}",
            info.line, info.column, end.line, end.column
        ));
    }
    out.push_str("],\"functions\":[");
    for (index, function) in functions.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":\"");
        out.push_str(&json_escape(&function.name));
        out.push_str("\",\"signature\":\"");
        out.push_str(&json_escape(&function.signature));
        out.push('"');
        if show_effects {
            out.push_str(",\"effect\":\"");
            out.push_str(&json_escape(&function.effect));
            out.push('"');
        }
        out.push('}');
    }
    out.push_str("]}");
    out
}

fn print_check_usage() {
    eprintln!("usage: skn check [file.kn] [--effects] [--short|--json] [--quiet]");
    eprintln!();
    eprintln!("With no file, type-check the current project entry.");
    eprintln!("  --effects       print stack effects");
    eprintln!("  --short         one line per diagnostic; no verbose spans");
    eprintln!("  --json          compact machine-readable JSON on stdout");
    eprintln!("  -q, --quiet     suppress the success summary");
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

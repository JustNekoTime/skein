use std::collections::HashMap;
use std::env;
use std::fs;
use std::process::ExitCode;

use pl_lexer::Span;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();

    match args.get(1).map(String::as_str) {
        Some("lex") => match args.get(2) {
            Some(path) => run_lex(path),
            None => usage("lex требует путь к файлу"),
        },
        Some("parse") => match args.get(2) {
            Some(path) => run_parse(path),
            None => usage("parse требует путь к файлу"),
        },
        Some("check") => match args.get(2) {
            Some(path) => run_check(path, &args[3..]),
            None => usage("check требует путь к файлу"),
        },
        Some("run") => match args.get(2) {
            Some(path) => run_run(path, &args[3..]),
            None => usage("run требует путь к файлу"),
        },
        Some("build") => match args.get(2) {
            Some(path) => run_build(path, &args[3..]),
            None => usage("build требует путь к файлу"),
        },
        Some("--version") | Some("-V") | Some("version") => {
            let profile = if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            };
            println!(
                "skn {} ({}, {})",
                env!("CARGO_PKG_VERSION"),
                option_env!("PL_GIT_COMMIT").unwrap_or("unknown"),
                profile
            );
            ExitCode::SUCCESS
        }
        Some("help") | Some("--help") | Some("-h") | None => {
            print_usage();
            ExitCode::SUCCESS
        }
        Some(other) => usage(&format!("неизвестная команда `{other}`")),
    }
}

fn run_lex(path: &str) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: не удалось прочитать `{path}`: {error}");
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
            print_diagnostic(path, &src, error.code, &error.message, error.span);
            ExitCode::FAILURE
        }
    }
}

fn run_parse(path: &str) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: не удалось прочитать `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    let (program, errors) = pl_parser::parse_source_all(&src);
    if let Some(program) = program {
        println!("{program:#?}");
    }
    for error in &errors {
        print_diagnostic(path, &src, error.code, &error.message, error.span);
    }
    if errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn run_check(path: &str, args: &[String]) -> ExitCode {
    let show_effects = args.iter().any(|arg| arg == "--effects");
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: не удалось прочитать `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    let program = match parse_or_report(path, &src) {
        Ok(program) => program,
        Err(()) => return ExitCode::FAILURE,
    };

    let report = pl_types::check_all(&program);
    if print_type_report(path, &src, &report) {
        return ExitCode::FAILURE;
    }
    let output = report.output;
    println!("check ok: {} functions", output.functions.len());
    for ((name, signature), (_, effect)) in output.functions.iter().zip(output.effects.iter()) {
        println!("  {name}: {signature}");
        if show_effects {
            println!("    effect: {effect}");
        }
    }
    ExitCode::SUCCESS
}

fn run_run(path: &str, args: &[String]) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: не удалось прочитать `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    let program = match parse_or_report(path, &src) {
        Ok(program) => program,
        Err(()) => return ExitCode::FAILURE,
    };

    let mut threads = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    let mut check = true;
    let mut index = 0;
    while let Some(argument) = args.get(index).map(String::as_str) {
        match argument {
            "--check" => {
                check = true;
                index += 1;
            }
            "--no-check" => {
                check = false;
                index += 1;
            }
            "--threads" => {
                let Some(value) = args.get(index + 1) else {
                    eprintln!("error: после --threads нужно число");
                    return ExitCode::FAILURE;
                };
                threads = match value.parse::<usize>() {
                    Ok(threads) if threads > 0 => threads,
                    _ => {
                        eprintln!("error: --threads ожидает положительное число");
                        return ExitCode::FAILURE;
                    }
                };
                index += 2;
            }
            _ => break,
        }
    }
    let program_args = &args[index..];

    if check {
        let report = pl_types::check_all(&program);
        if print_type_report(path, &src, &report) {
            return ExitCode::FAILURE;
        }
    }

    let program_args = program_args.to_vec();
    match std::thread::Builder::new()
        .name("pl-main".into())
        .stack_size(128 * 1024 * 1024)
        .spawn(move || {
            pl_interp::run_with_threads(&program, &program_args, threads).map_err(|error| {
                let exit_code = error.exit_code();
                let trace = error.trace().to_vec();
                let output = error.output().to_string();
                (error.message, exit_code, trace, output)
            })
        })
        .expect("spawn interpreter thread")
        .join()
        .expect("join interpreter thread")
    {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err((message, exit_code, trace, output)) => {
            print!("{output}");
            if let Some(code) = exit_code {
                return ExitCode::from(code as u8);
            }
            print_runtime_error(path, &src, &message, &trace);
            ExitCode::FAILURE
        }
    }
}

fn run_build(path: &str, args: &[String]) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: не удалось прочитать `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    let program = match parse_or_report(path, &src) {
        Ok(program) => program,
        Err(()) => return ExitCode::FAILURE,
    };

    let report = pl_types::check_all(&program);
    if print_type_report(path, &src, &report) {
        return ExitCode::FAILURE;
    }

    let module = match pl_ir::lower(&program) {
        Ok(module) => module,
        Err(error) => {
            print_diagnostic(path, &src, "PL0300", &error.message, error.span);
            return ExitCode::FAILURE;
        }
    };

    let build = match parse_build_args(args) {
        Ok(build) => build,
        Err(message) => return usage(&message),
    };

    let mut trace_names = HashMap::new();
    let mut debug_functions = Vec::new();
    for item in &program.items {
        if let pl_ast::Item::Fn(function) = item {
            let info = line_info(&src, function.span.start);
            trace_names.insert(
                function.name.name.clone(),
                format!(
                    "{} ({}:{}:{})",
                    function.name.name, path, info.line, info.column
                ),
            );
            debug_functions.push(pl_codegen::DebugFunction {
                name: function.name.name.clone(),
                file: path.to_string(),
                line: info.line as u64,
                column: info.column as u64,
            });
        }
    }

    let elf = match pl_codegen::compile_with(
        &module,
        pl_codegen::Options {
            optimize: build.release,
            target: build.target,
            trace_names,
            debug_functions,
        },
    ) {
        Ok(elf) => elf,
        Err(error) => {
            eprintln!("error[PL0301]: нативная кодогенерация: {error}");
            return ExitCode::FAILURE;
        }
    };

    let output = build.output;
    if let Err(error) = fs::write(&output, elf) {
        eprintln!("error: не удалось записать `{output}`: {error}");
        return ExitCode::FAILURE;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(error) = fs::set_permissions(&output, fs::Permissions::from_mode(0o755)) {
            eprintln!("error: не удалось сделать `{output}` исполняемым: {error}");
            return ExitCode::FAILURE;
        }
    }

    println!("build ok: {output}");
    ExitCode::SUCCESS
}

struct BuildArgs {
    output: String,
    release: bool,
    target: pl_codegen::Target,
}

fn parse_build_args(args: &[String]) -> Result<BuildArgs, String> {
    let mut output = None;
    let mut release = false;
    let mut target = if cfg!(target_arch = "aarch64") {
        pl_codegen::Target::Aarch64
    } else {
        pl_codegen::Target::X86_64
    };
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-o" | "--output" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("после -o нужен путь".into());
                };
                output = Some(value.clone());
                index += 2;
            }
            "--release" => {
                release = true;
                index += 1;
            }
            "--target" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("после --target нужен triple".into());
                };
                target = match value.as_str() {
                    "x86_64" | "x86_64-unknown-linux-gnu" => pl_codegen::Target::X86_64,
                    "aarch64" | "arm64" | "aarch64-unknown-linux-gnu" => {
                        pl_codegen::Target::Aarch64
                    }
                    other => return Err(format!("неизвестный target `{other}`")),
                };
                index += 2;
            }
            other => return Err(format!("неизвестный аргумент build: `{other}`")),
        }
    }
    Ok(BuildArgs {
        output: output.unwrap_or_else(|| "a.out".to_string()),
        release,
        target,
    })
}

fn usage(message: &str) -> ExitCode {
    eprintln!("error: {message}");
    eprintln!();
    print_usage();
    ExitCode::FAILURE
}

fn print_usage() {
    eprintln!(
        "Skein {} — язык и компилятор (skn)",
        env!("CARGO_PKG_VERSION")
    );
    eprintln!();
    eprintln!("usage:");
    eprintln!("  skn lex <file.kn>                 показать токены");
    eprintln!("  skn parse <file.kn>               показать AST");
    eprintln!("  skn check <file.kn> [--effects]   проверить типы и стек-эффекты");
    eprintln!("  skn run <file.kn> [--check] [--threads N] [args...]  выполнить в интерпретаторе");
    eprintln!("  skn build <file.kn> [-o path] [--release] [--target x86_64|aarch64]");
    eprintln!("  skn --version                     показать версию");
}

struct LineInfo<'a> {
    line: usize,
    column: usize,
    start: usize,
    end: usize,
    text: &'a str,
}

fn line_info(src: &str, offset: usize) -> LineInfo<'_> {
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

fn parse_or_report(path: &str, src: &str) -> Result<pl_ast::Program, ()> {
    let (program, errors) = pl_parser::parse_source_all(src);
    for error in &errors {
        print_diagnostic(path, src, error.code, &error.message, error.span);
    }
    if errors.is_empty() {
        program.ok_or(())
    } else {
        Err(())
    }
}

fn print_type_report(path: &str, src: &str, report: &pl_types::CheckReport) -> bool {
    for error in &report.errors {
        print_diagnostic(path, src, error.code, &error.message, error.span);
    }
    !report.errors.is_empty()
}

fn print_diagnostic(path: &str, src: &str, code: &str, message: &str, span: Span) {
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

fn print_runtime_error(path: &str, src: &str, message: &str, trace: &[pl_interp::TraceFrame]) {
    eprintln!("runtime error[PL0200]: {message}");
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

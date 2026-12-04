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
            print_diagnostic(path, &src, &error.message, error.span);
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

    match pl_parser::parse_source(&src) {
        Ok(program) => {
            println!("{program:#?}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            print_diagnostic(path, &src, &error.message, error.span);
            ExitCode::FAILURE
        }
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

    let program = match pl_parser::parse_source(&src) {
        Ok(program) => program,
        Err(error) => {
            print_diagnostic(path, &src, &error.message, error.span);
            return ExitCode::FAILURE;
        }
    };

    match pl_types::check(&program) {
        Ok(output) => {
            println!("check ok: {} functions", output.functions.len());
            for ((name, signature), (_, effect)) in
                output.functions.iter().zip(output.effects.iter())
            {
                println!("  {name}: {signature}");
                if show_effects {
                    println!("    effect: {effect}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            print_diagnostic(path, &src, &error.message, error.span);
            ExitCode::FAILURE
        }
    }
}

fn run_run(path: &str, args: &[String]) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: не удалось прочитать `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };

    let program = match pl_parser::parse_source(&src) {
        Ok(program) => program,
        Err(error) => {
            print_diagnostic(path, &src, &error.message, error.span);
            return ExitCode::FAILURE;
        }
    };

    let mut threads = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    let mut program_args = args;
    if program_args.first().map(String::as_str) == Some("--threads") {
        let Some(value) = program_args.get(1) else {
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
        program_args = &program_args[2..];
    }

    let program_args = program_args.to_vec();
    match std::thread::Builder::new()
        .name("pl-main".into())
        .stack_size(128 * 1024 * 1024)
        .spawn(move || {
            pl_interp::run_with_threads(&program, &program_args, threads).map_err(|error| {
                let exit_code = error.exit_code();
                (error.message, exit_code)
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
        Err((message, exit_code)) => {
            if let Some(code) = exit_code {
                return ExitCode::from(code as u8);
            }
            eprintln!("runtime error: {message}");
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

    let program = match pl_parser::parse_source(&src) {
        Ok(program) => program,
        Err(error) => {
            print_diagnostic(path, &src, &error.message, error.span);
            return ExitCode::FAILURE;
        }
    };

    if let Err(error) = pl_types::check(&program) {
        print_diagnostic(path, &src, &error.message, error.span);
        return ExitCode::FAILURE;
    }

    let module = match pl_ir::lower(&program) {
        Ok(module) => module,
        Err(error) => {
            print_diagnostic(path, &src, &error.message, error.span);
            return ExitCode::FAILURE;
        }
    };

    let build = match parse_build_args(args) {
        Ok(build) => build,
        Err(message) => return usage(&message),
    };

    let elf = match pl_codegen::compile_with(
        &module,
        pl_codegen::Options {
            optimize: build.release,
            target: build.target,
        },
    ) {
        Ok(elf) => elf,
        Err(error) => {
            eprintln!("error: нативная кодогенерация: {error}");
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
    let mut target = pl_codegen::Target::X86_64;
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
    eprintln!("PL — скелет компилятора");
    eprintln!();
    eprintln!("usage:");
    eprintln!("  pl lex <file.pl>                 показать токены");
    eprintln!("  pl parse <file.pl>               показать AST");
    eprintln!("  pl check <file.pl> [--effects]   проверить типы и стек-эффекты");
    eprintln!("  pl run <file.pl> [--threads N] [args...]  выполнить в интерпретаторе");
    eprintln!("  pl build <file.pl> [-o path] [--release]  статический ELF x86-64 (a.out)");
}

fn print_diagnostic(path: &str, src: &str, message: &str, span: Span) {
    let offset = span.start.min(src.len());
    let line_start = src[..offset]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let line = src[..offset].bytes().filter(|&byte| byte == b'\n').count() + 1;
    let column = src[line_start..offset].chars().count() + 1;
    let line_end = src[line_start..]
        .find('\n')
        .map(|index| line_start + index)
        .unwrap_or(src.len());
    let line_text = &src[line_start..line_end];
    let caret_padding = " ".repeat(column.saturating_sub(1));

    eprintln!("error: {message}");
    eprintln!(" --> {path}:{line}:{column}");
    eprintln!("  |");
    eprintln!("{line:>2} | {line_text}");
    eprintln!("  | {caret_padding}^");
}

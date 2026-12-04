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
            Some(path) => run_check(path),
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

fn run_check(path: &str) -> ExitCode {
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
            for (name, signature) in output.functions {
                println!("  {name}: {signature}");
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

    match pl_interp::run(&program, args) {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            if let Some(code) = error.exit_code() {
                return ExitCode::from(code as u8);
            }
            eprintln!("runtime error: {error}");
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

    let elf = match pl_codegen::compile(&module) {
        Ok(elf) => elf,
        Err(error) => {
            eprintln!("error: нативная кодогенерация: {error}");
            return ExitCode::FAILURE;
        }
    };

    let output = match build_output_path(path, args) {
        Ok(output) => output,
        Err(message) => return usage(&message),
    };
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

fn build_output_path(_path: &str, args: &[String]) -> Result<String, String> {
    let mut output = None;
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
            other => return Err(format!("неизвестный аргумент build: `{other}`")),
        }
    }
    if let Some(output) = output {
        return Ok(output);
    }
    Ok("a.out".to_string())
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
    eprintln!("  pl check <file.pl>               проверить типы");
    eprintln!("  pl run <file.pl> [args...]       выполнить в M1-интерпретаторе");
    eprintln!("  pl build <file.pl> [-o path]     собрать статический ELF x86-64 (a.out)");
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

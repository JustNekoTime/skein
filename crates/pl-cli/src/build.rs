// ---------------------------------------------------------------------------
// Building and running
// ---------------------------------------------------------------------------

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::diagnostics::{
    line_info, parse_or_report, print_diagnostic, print_runtime_error, print_type_report,
};
use crate::project::{
    find_project, missing_project, print_project_build_help, run_project_build, run_project_run,
};
use crate::{
    available_threads, exit_code_from_u8, host_target, is_build_step, looks_like_source,
    parse_target, usage,
};

pub(crate) fn run_build_command(args: &[String]) -> ExitCode {
    if let Some(first) = args.first() {
        if !is_build_step(first) && looks_like_source(first) {
            return run_build_file(first, &args[1..]);
        }
    }

    let project = match find_project() {
        Ok(project) => project,
        Err(code) => return code,
    };

    if args
        .first()
        .is_some_and(|arg| matches!(arg.as_str(), "help" | "--help" | "-h"))
    {
        match &project {
            Some(project) => print_project_build_help(project),
            None => print_build_usage(),
        }
        return ExitCode::SUCCESS;
    }

    let Some(project) = project else {
        return usage("build requires a file path or a project (skein.skn)");
    };

    run_project_build(project, args)
}

pub(crate) fn run_run_command(args: &[String]) -> ExitCode {
    if let Some(first) = args.first() {
        if !first.starts_with('-') && looks_like_source(first) {
            return run_run_file(first, &args[1..]);
        }
    }

    let project = match find_project() {
        Ok(Some(project)) => project,
        Ok(None) => return missing_project(),
        Err(code) => return code,
    };
    run_project_run(project, args)
}

fn run_run_file(path: &str, args: &[String]) -> ExitCode {
    let mut threads = available_threads();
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
                    eprintln!("error: --threads requires a number");
                    return ExitCode::FAILURE;
                };
                threads = match value.parse::<usize>() {
                    Ok(threads) if threads > 0 => threads,
                    _ => {
                        eprintln!("error: --threads expects a positive number");
                        return ExitCode::FAILURE;
                    }
                };
                index += 2;
            }
            _ => break,
        }
    }
    run_interpreter(Path::new(path), &args[index..], check, threads)
}

pub(crate) fn run_interpreter(
    path: &Path,
    program_args: &[String],
    check: bool,
    threads: usize,
) -> ExitCode {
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

    if check {
        let report = pl_types::check_all(&program);
        if print_type_report(&label, &src, &report) {
            return ExitCode::FAILURE;
        }
    }

    let program_args = program_args.to_vec();
    match std::thread::Builder::new()
        .name("skein-main".into())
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
                return exit_code_from_u8(code);
            }
            print_runtime_error(&label, &src, &message, &trace);
            ExitCode::FAILURE
        }
    }
}

fn run_build_file(path: &str, args: &[String]) -> ExitCode {
    let build = match parse_build_args(args) {
        Ok(build) => build,
        Err(message) => return usage(&message),
    };
    if build_file(
        Path::new(path),
        Path::new(&build.output),
        build.release,
        build.target,
    ) {
        if !build.quiet {
            println!("build ok: {}", build.output);
        }
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub(crate) fn build_file(
    path: &Path,
    output: &Path,
    release: bool,
    target: pl_codegen::Target,
) -> bool {
    let label = path.display().to_string();
    let src = match fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("error: failed to read `{label}`: {error}");
            return false;
        }
    };

    let program = match parse_or_report(&label, &src) {
        Ok(program) => program,
        Err(()) => return false,
    };

    let report = pl_types::check_all(&program);
    if print_type_report(&label, &src, &report) {
        return false;
    }

    let module = match pl_ir::lower(&program) {
        Ok(module) => module,
        Err(error) => {
            print_diagnostic(
                &label,
                &src,
                pl_diagnostics::ErrorCode::Logic.as_str(),
                &error.message,
                error.span,
            );
            return false;
        }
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
                    function.name.name, label, info.line, info.column
                ),
            );
            debug_functions.push(pl_codegen::DebugFunction {
                name: function.name.name.clone(),
                file: label.clone(),
                line: info.line as u64,
                column: info.column as u64,
            });
        }
    }

    let elf = match pl_codegen::compile_with(
        &module,
        pl_codegen::Options {
            optimize: release,
            target,
            trace_names,
            debug_functions,
        },
    ) {
        Ok(elf) => elf,
        Err(error) => {
            eprintln!(
                "error[{}]: native code generation: {error}",
                pl_diagnostics::ErrorCode::Codegen
            );
            return false;
        }
    };

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(error) = fs::create_dir_all(parent) {
                eprintln!("error: failed to create `{}`: {error}", parent.display());
                return false;
            }
        }
    }
    if let Err(error) = fs::write(output, elf) {
        eprintln!("error: failed to write `{}`: {error}", output.display());
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(error) = fs::set_permissions(output, fs::Permissions::from_mode(0o755)) {
            eprintln!(
                "error: failed to make `{}` executable: {error}",
                output.display()
            );
            return false;
        }
    }

    true
}

struct BuildArgs {
    output: String,
    release: bool,
    target: pl_codegen::Target,
    quiet: bool,
}

fn parse_build_args(args: &[String]) -> Result<BuildArgs, String> {
    let mut output = None;
    let mut release = false;
    let mut target = host_target();
    let mut quiet = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-o" | "--output" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("a path is required after -o".into());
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
                    return Err("a target triple is required after --target".into());
                };
                target = parse_target(value)?;
                index += 2;
            }
            "--quiet" | "-q" => {
                quiet = true;
                index += 1;
            }
            other => return Err(format!("unknown build argument: `{other}`")),
        }
    }
    Ok(BuildArgs {
        output: output.unwrap_or_else(|| "a.out".to_string()),
        release,
        target,
        quiet,
    })
}

fn print_build_usage() {
    eprintln!(
        "usage: skn build <file.kn> [-o path] [--release] [--target x86_64|aarch64] [--quiet]"
    );
    eprintln!("       skn build [install|run|check|clean] [options] [-- args...]");
    eprintln!("       skn build --help                  list project steps and options");
    eprintln!();
    eprintln!("With no file, build the current project (`skein.skn`).");
}

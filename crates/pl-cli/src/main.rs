use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use pl_lexer::Span;
use pl_project::{MANIFEST_NAME, Project, ProjectError};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();

    match args.get(1).map(String::as_str) {
        Some("init") | Some("new") => run_init(&args[2..]),
        Some("lex") => match args.get(2) {
            Some(path) => run_lex(path),
            None => usage("lex requires a file path"),
        },
        Some("parse") => match args.get(2) {
            Some(path) => run_parse(path),
            None => usage("parse requires a file path"),
        },
        Some("check") => run_check_command(&args[2..]),
        Some("run") => run_run_command(&args[2..]),
        Some("build") => run_build_command(&args[2..]),
        Some("clean") => run_clean_command(&args[2..]),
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
        Some(other) => usage(&format!("unknown command `{other}`")),
    }
}

// ---------------------------------------------------------------------------
// Project commands
// ---------------------------------------------------------------------------

fn run_init(args: &[String]) -> ExitCode {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_init_usage();
        return ExitCode::SUCCESS;
    }
    if args.len() > 1 {
        return usage("init accepts at most one project name");
    }

    let (root, name, explicit_path) = if let Some(path) = args.first() {
        if path.is_empty() {
            return usage("project name must not be empty");
        }
        let root = PathBuf::from(path);
        let name = root
            .file_name()
            .and_then(|name| name.to_str())
            .map(sanitize_name)
            .unwrap_or_else(|| "skein-app".to_string());
        (root, name, true)
    } else {
        let cwd = match env::current_dir() {
            Ok(cwd) => cwd,
            Err(error) => {
                eprintln!("error: failed to read the current directory: {error}");
                return ExitCode::FAILURE;
            }
        };
        let name = cwd
            .file_name()
            .and_then(|name| name.to_str())
            .map(sanitize_name)
            .unwrap_or_else(|| "skein-app".to_string());
        (cwd, name, false)
    };

    if root.exists() && !root.is_dir() {
        eprintln!(
            "error: `{}` already exists and is not a directory",
            root.display()
        );
        return ExitCode::FAILURE;
    }
    if root.join(MANIFEST_NAME).exists() {
        eprintln!(
            "error: `{}` already contains a `{MANIFEST_NAME}`",
            root.display()
        );
        return ExitCode::FAILURE;
    }

    let src_dir = root.join("src");
    if let Err(error) = fs::create_dir_all(&src_dir) {
        eprintln!("error: failed to create `{}`: {error}", src_dir.display());
        return ExitCode::FAILURE;
    }

    let manifest = format!(
        r#"# Skein project manifest.
%{{
  name: "{name}",
  version: "0.1.0",
  entry: "src/main.kn",
  description: "A new Skein project",
}}
"#
    );
    let source = format!(
        r#"# {name}: a new Skein project.
fn main() {{
  println("hello, skein")
}}
"#
    );
    let gitignore = "/out\n/.skein-cache\n";

    for (path, contents) in [
        (root.join(MANIFEST_NAME), manifest),
        (src_dir.join("main.kn"), source),
        (root.join(".gitignore"), gitignore.to_string()),
    ] {
        if let Err(error) = fs::write(&path, contents) {
            eprintln!("error: failed to write `{}`: {error}", path.display());
            return ExitCode::FAILURE;
        }
    }

    println!("created project `{name}` in `{}`", root.display());
    println!("  {MANIFEST_NAME}");
    println!("  src/main.kn");
    println!("  .gitignore");
    println!();
    println!("next:");
    if explicit_path {
        println!("  cd {}", root.display());
    }
    println!("  skn build run");
    ExitCode::SUCCESS
}

fn run_build_command(args: &[String]) -> ExitCode {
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

fn run_project_build(project: Project, args: &[String]) -> ExitCode {
    if help_requested(args) {
        print_project_build_help(&project);
        return ExitCode::SUCCESS;
    }

    let options = match parse_project_build_args(args) {
        Ok(options) => options,
        Err(message) => return usage(&message),
    };

    if options.step == ProjectStep::Run && options.target != host_target() {
        eprintln!("error: cannot run a cross-compiled binary; build it and copy it to the target");
        return ExitCode::FAILURE;
    }

    match options.step {
        ProjectStep::Check => run_check_path(&project.entry_path(), options.effects),
        ProjectStep::Clean => clean_project(&project),
        ProjectStep::Install | ProjectStep::Run => {
            let output = options
                .output
                .map(|path| {
                    if path.is_absolute() {
                        path
                    } else {
                        project.root.join(path)
                    }
                })
                .unwrap_or_else(|| project.binary_path());

            if !build_file(
                &project.entry_path(),
                &output,
                options.release,
                options.target,
            ) {
                return ExitCode::FAILURE;
            }
            println!("build ok: {}", display_relative(&project.root, &output));

            if options.step == ProjectStep::Run {
                let status = Command::new(&output)
                    .args(&options.program_args)
                    .current_dir(&project.root)
                    .status();
                match status {
                    Ok(status) => return exit_code(status.code()),
                    Err(error) => {
                        eprintln!("error: failed to run `{}`: {error}", output.display());
                        return ExitCode::FAILURE;
                    }
                }
            }
            ExitCode::SUCCESS
        }
    }
}

fn run_clean_command(args: &[String]) -> ExitCode {
    if help_requested(args) {
        print_project_build_help_for_clean();
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        return usage("clean does not accept arguments");
    }
    let project = match find_project() {
        Ok(Some(project)) => project,
        Ok(None) => return missing_project(),
        Err(code) => return code,
    };
    clean_project(&project)
}

fn clean_project(project: &Project) -> ExitCode {
    let mut removed = 0;
    for path in [project.output_dir(), project.cache_dir()] {
        if path.exists() {
            if let Err(error) = fs::remove_dir_all(&path) {
                eprintln!("error: failed to remove `{}`: {error}", path.display());
                return ExitCode::FAILURE;
            }
            println!("removed: {}", display_relative(&project.root, &path));
            removed += 1;
        }
    }
    if removed == 0 {
        println!("nothing to clean");
    }
    ExitCode::SUCCESS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectStep {
    Install,
    Run,
    Check,
    Clean,
}

struct ProjectBuildOptions {
    step: ProjectStep,
    release: bool,
    target: pl_codegen::Target,
    output: Option<PathBuf>,
    effects: bool,
    program_args: Vec<String>,
}

fn parse_project_build_args(args: &[String]) -> Result<ProjectBuildOptions, String> {
    let mut step = None;
    let mut release = false;
    let mut target = host_target();
    let mut output = None;
    let mut effects = false;
    let mut program_args = Vec::new();
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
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
            "-o" | "--output" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("a path is required after -o".into());
                };
                output = Some(PathBuf::from(value));
                index += 2;
            }
            "--effects" => {
                effects = true;
                index += 1;
            }
            "--" => {
                program_args = args[index + 1..].to_vec();
                break;
            }
            "install" | "run" | "check" | "clean" if step.is_none() => {
                step = Some(match args[index].as_str() {
                    "install" => ProjectStep::Install,
                    "run" => ProjectStep::Run,
                    "check" => ProjectStep::Check,
                    "clean" => ProjectStep::Clean,
                    _ => unreachable!(),
                });
                index += 1;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown build option: `{other}`"));
            }
            other => {
                return Err(format!(
                    "unknown build step `{other}`; expected install, run, check, or clean"
                ));
            }
        }
    }

    let step = step.unwrap_or(ProjectStep::Install);
    if !program_args.is_empty() && step != ProjectStep::Run {
        return Err("program arguments are only valid with `build run`".into());
    }
    if effects && step != ProjectStep::Check {
        return Err("--effects is only valid with `build check`".into());
    }
    if output.is_some() && matches!(step, ProjectStep::Check | ProjectStep::Clean) {
        return Err("-o/--output is only valid for build and run steps".into());
    }

    Ok(ProjectBuildOptions {
        step,
        release,
        target,
        output,
        effects,
        program_args,
    })
}

fn is_build_step(value: &str) -> bool {
    matches!(value, "install" | "run" | "check" | "clean" | "help")
}

fn looks_like_source(value: &str) -> bool {
    value.ends_with(".kn") || Path::new(value).is_file()
}

fn help_requested(args: &[String]) -> bool {
    for arg in args {
        if arg == "--" {
            return false;
        }
        if matches!(arg.as_str(), "help" | "--help" | "-h") {
            return true;
        }
    }
    false
}

fn find_project() -> Result<Option<Project>, ExitCode> {
    let cwd = match env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => {
            eprintln!("error: failed to read the current directory: {error}");
            return Err(ExitCode::FAILURE);
        }
    };
    match Project::discover(&cwd) {
        Ok(project) => Ok(project),
        Err(error) => {
            report_project_error(error);
            Err(ExitCode::FAILURE)
        }
    }
}

fn report_project_error(error: ProjectError) {
    match error {
        ProjectError::Io { path, source } => {
            eprintln!("error: failed to read `{}`: {source}", path.display());
        }
        ProjectError::Manifest {
            path,
            source,
            error,
        } => {
            print_diagnostic(
                &path.display().to_string(),
                &source,
                error.code.as_str(),
                &error.message,
                error.span,
            );
        }
    }
}

fn missing_project() -> ExitCode {
    eprintln!("error: no `{MANIFEST_NAME}` found in this directory or its parents");
    eprintln!("hint: run `skn init` to create a project");
    ExitCode::FAILURE
}

// ---------------------------------------------------------------------------
// File commands
// ---------------------------------------------------------------------------

fn run_lex(path: &str) -> ExitCode {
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

fn run_parse(path: &str) -> ExitCode {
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

fn run_check_command(args: &[String]) -> ExitCode {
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

fn run_check_path(path: &Path, show_effects: bool) -> ExitCode {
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

fn run_run_command(args: &[String]) -> ExitCode {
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

fn run_project_run(project: Project, args: &[String]) -> ExitCode {
    if help_requested(args) {
        print_project_run_help(&project);
        return ExitCode::SUCCESS;
    }

    let mut threads = available_threads();
    let mut check = true;
    let mut program_args = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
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
                    return usage("--threads requires a number");
                };
                threads = match value.parse::<usize>() {
                    Ok(threads) if threads > 0 => threads,
                    _ => return usage("--threads expects a positive number"),
                };
                index += 2;
            }
            "--" => {
                program_args = args[index + 1..].to_vec();
                break;
            }
            other => {
                return usage(&format!(
                    "unexpected argument `{other}`; use `--` to pass program arguments"
                ));
            }
        }
    }

    run_interpreter(&project.entry_path(), &program_args, check, threads)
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

fn run_interpreter(path: &Path, program_args: &[String], check: bool, threads: usize) -> ExitCode {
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
        println!("build ok: {}", build.output);
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_file(path: &Path, output: &Path, release: bool, target: pl_codegen::Target) -> bool {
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
}

fn parse_build_args(args: &[String]) -> Result<BuildArgs, String> {
    let mut output = None;
    let mut release = false;
    let mut target = host_target();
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
            other => return Err(format!("unknown build argument: `{other}`")),
        }
    }
    Ok(BuildArgs {
        output: output.unwrap_or_else(|| "a.out".to_string()),
        release,
        target,
    })
}

fn host_target() -> pl_codegen::Target {
    pl_codegen::Target::host()
}

fn parse_target(value: &str) -> Result<pl_codegen::Target, String> {
    match value {
        "x86_64" | "x86_64-unknown-linux-gnu" => Ok(pl_codegen::Target::X86_64),
        "aarch64" | "arm64" | "aarch64-unknown-linux-gnu" => Ok(pl_codegen::Target::Aarch64),
        other => Err(format!("unknown target `{other}`")),
    }
}

fn available_threads() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
}

fn exit_code(code: Option<i32>) -> ExitCode {
    match code {
        Some(code) => exit_code_from_u8(code),
        None => ExitCode::FAILURE,
    }
}

fn exit_code_from_u8(code: i32) -> ExitCode {
    ExitCode::from(code.clamp(0, 255) as u8)
}

// ---------------------------------------------------------------------------
// Help and diagnostics
// ---------------------------------------------------------------------------

fn usage(message: &str) -> ExitCode {
    eprintln!("error: {message}");
    eprintln!();
    print_usage();
    ExitCode::FAILURE
}

fn print_usage() {
    eprintln!(
        "Skein {} — language and compiler (skn)",
        env!("CARGO_PKG_VERSION")
    );
    eprintln!();
    eprintln!("usage:");
    eprintln!("  skn init [name]                    create a new project");
    eprintln!("  skn build [file.kn] [options]      build a source file");
    eprintln!("  skn build [step] [options] [-- args...]  build a project");
    eprintln!("  skn run [file.kn] [args...]        run in the interpreter");
    eprintln!("  skn check [file.kn] [--effects]    check types and stack effects");
    eprintln!("  skn clean                          remove project build output");
    eprintln!("  skn lex <file.kn>                  show tokens");
    eprintln!("  skn parse <file.kn>                show the AST");
    eprintln!("  skn --version                      show the version");
}

fn print_init_usage() {
    eprintln!("usage: skn init [name]");
    eprintln!();
    eprintln!("Create `skein.skn`, `src/main.kn`, and `.gitignore`.");
    eprintln!("With no name, initialize the current directory.");
}

fn print_check_usage() {
    eprintln!("usage: skn check [file.kn] [--effects]");
    eprintln!();
    eprintln!("With no file, type-check the current project entry.");
}

fn print_project_build_help(project: &Project) {
    println!("Skein {} — project build", env!("CARGO_PKG_VERSION"));
    println!(
        "project: {} ({})",
        project.manifest.name,
        project.manifest_path.display()
    );
    println!();
    println!("steps:");
    println!("  install   build the project binary (default)");
    println!("  run       build, then run the project");
    println!("  check     type-check the project");
    println!("  clean     remove generated files");
    println!();
    println!("options:");
    println!("  --release             optimize the build");
    println!("  --target <triple>     x86_64 or aarch64");
    println!("  -o, --output <path>   override the output path");
    println!("  --effects             print stack effects with `check`");
    println!("  --help                show this help");
    println!();
    println!("program arguments after `--` are passed to `build run`.");
}

fn print_project_build_help_for_clean() {
    println!("usage: skn clean");
    println!();
    println!("Remove the project `out/` and `.skein-cache/` directories.");
}

fn print_project_run_help(project: &Project) {
    println!("usage: skn run [--check|--no-check] [--threads N] [-- args...]");
    println!();
    println!(
        "Run `{}` from `{}` in the interpreter.",
        project.manifest.entry.display(),
        project.root.display()
    );
    println!("Use `skn build run` to build and run the native binary.");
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
        print_diagnostic(path, src, error.code.as_str(), &error.message, error.span);
    }
    if errors.is_empty() {
        program.ok_or(())
    } else {
        Err(())
    }
}

fn print_type_report(path: &str, src: &str, report: &pl_types::CheckReport) -> bool {
    for error in &report.errors {
        print_diagnostic(path, src, error.code.as_str(), &error.message, error.span);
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

fn display_relative(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative.display().to_string(),
        Ok(_) => ".".to_string(),
        Err(_) => path.display().to_string(),
    }
}

fn print_build_usage() {
    eprintln!("usage: skn build <file.kn> [-o path] [--release] [--target x86_64|aarch64]");
    eprintln!("       skn build [install|run|check|clean] [options] [-- args...]");
    eprintln!();
    eprintln!("With no file, build the current project (`skein.skn`).");
}

fn sanitize_name(input: &str) -> String {
    let mut out = String::new();
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(64).collect();
    if out.is_empty() {
        "skein-app".to_string()
    } else {
        out
    }
}

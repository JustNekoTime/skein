// ---------------------------------------------------------------------------
// Project commands
// ---------------------------------------------------------------------------

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use pl_project::{MANIFEST_NAME, Project, ProjectError};

use crate::build::{build_file, run_interpreter};
use crate::diagnostics::{OutputFormat, print_diagnostic, run_check_path};
use crate::{
    available_threads, display_relative, exit_code, help_requested, host_target, parse_target,
    sanitize_name, usage,
};

pub(crate) fn run_init(args: &[String]) -> ExitCode {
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

pub(crate) fn run_project_build(project: Project, args: &[String]) -> ExitCode {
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
        ProjectStep::Check => run_check_path(
            &project.entry_path(),
            options.effects,
            options.format,
            options.quiet,
        ),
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
            if !options.quiet {
                println!("build ok: {}", display_relative(&project.root, &output));
            }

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

pub(crate) fn run_clean_command(args: &[String]) -> ExitCode {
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
    format: OutputFormat,
    quiet: bool,
    program_args: Vec<String>,
}

fn parse_project_build_args(args: &[String]) -> Result<ProjectBuildOptions, String> {
    let mut step = None;
    let mut release = false;
    let mut target = host_target();
    let mut output = None;
    let mut effects = false;
    let mut format = OutputFormat::Human;
    let mut quiet = false;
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
            "--short" => {
                format = OutputFormat::Short;
                index += 1;
            }
            "--json" => {
                format = OutputFormat::Json;
                index += 1;
            }
            "--quiet" | "-q" => {
                quiet = true;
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
    if format != OutputFormat::Human && step != ProjectStep::Check {
        return Err("--short/--json is only valid with `build check`".into());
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
        format,
        quiet,
        program_args,
    })
}

pub(crate) fn find_project() -> Result<Option<Project>, ExitCode> {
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

pub(crate) fn missing_project() -> ExitCode {
    eprintln!("error: no `{MANIFEST_NAME}` found in this directory or its parents");
    eprintln!("hint: run `skn init` to create a project");
    ExitCode::FAILURE
}

pub(crate) fn run_project_run(project: Project, args: &[String]) -> ExitCode {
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

fn print_init_usage() {
    eprintln!("usage: skn init [name]");
    eprintln!();
    eprintln!("Create `skein.skn`, `src/main.kn`, and `.gitignore`.");
    eprintln!("With no name, initialize the current directory.");
}

pub(crate) fn print_project_build_help(project: &Project) {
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
    println!("  --short               one-line diagnostics with `check`");
    println!("  --json                machine-readable JSON with `check`");
    println!("  -q, --quiet           suppress build/check success output");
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

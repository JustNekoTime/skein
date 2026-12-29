mod build;
mod diagnostics;
mod doc;
mod project;

use std::env;
use std::path::Path;
use std::process::ExitCode;

use build::{run_build_command, run_run_command};
use diagnostics::{run_check_command, run_lex, run_parse};
use project::{run_clean_command, run_init};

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
        Some("doc") | Some("stdlib") => doc::run_doc(&args[2..]),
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

pub(crate) fn is_build_step(value: &str) -> bool {
    matches!(value, "install" | "run" | "check" | "clean" | "help")
}

pub(crate) fn looks_like_source(value: &str) -> bool {
    value.ends_with(".kn") || Path::new(value).is_file()
}

pub(crate) fn help_requested(args: &[String]) -> bool {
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

pub(crate) fn host_target() -> pl_codegen::Target {
    pl_codegen::Target::host()
}

pub(crate) fn parse_target(value: &str) -> Result<pl_codegen::Target, String> {
    match value {
        "x86_64" | "x86_64-unknown-linux-gnu" => Ok(pl_codegen::Target::X86_64),
        "aarch64" | "arm64" | "aarch64-unknown-linux-gnu" => Ok(pl_codegen::Target::Aarch64),
        other => Err(format!("unknown target `{other}`")),
    }
}

pub(crate) fn available_threads() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
}

pub(crate) fn exit_code(code: Option<i32>) -> ExitCode {
    match code {
        Some(code) => exit_code_from_u8(code),
        None => ExitCode::FAILURE,
    }
}

pub(crate) fn exit_code_from_u8(code: i32) -> ExitCode {
    ExitCode::from(code.clamp(0, 255) as u8)
}

pub(crate) fn usage(message: &str) -> ExitCode {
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
    eprintln!("  skn check [file.kn] [options]      check types and stack effects");
    eprintln!("  skn doc [builtin]                  show builtin signatures");
    eprintln!("  skn clean                          remove project build output");
    eprintln!("  skn lex <file.kn>                  show tokens");
    eprintln!("  skn parse <file.kn>                show the AST");
    eprintln!("  skn --version                      show the version");
}

pub(crate) fn display_relative(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative.display().to_string(),
        Ok(_) => ".".to_string(),
        Err(_) => path.display().to_string(),
    }
}

pub(crate) fn sanitize_name(input: &str) -> String {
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

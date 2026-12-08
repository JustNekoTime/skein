//! Differential test: the same program must print the same stdout when it runs
//! in the tree-walking interpreter (`skn run`) and when it is compiled by the
//! native backend (`skn build` + execute the ELF).
//!
//! The standard library exists twice — as `Builtin` dispatch in `pl-interp` and
//! as lowered runtime stubs in `pl-ir`/`pl-codegen` — so a divergence is silent
//! by default: both backends "work", they just disagree. Nothing else in the
//! suite compares them, because expected-output tests pin one backend at a time.
//!
//! Every example under `examples/` must appear either in [`CASES`] (compared
//! byte for byte) or in [`SKIPPED`] with a written reason, so adding an example
//! forces a decision instead of quietly shrinking coverage.
//!
//! This test deliberately does not encode expected output: it compares the two
//! backends against each other. Two identically wrong backends still pass, so it
//! complements, and does not replace, the golden tests.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// A backend that hangs would hang CI, so every run gets a hard deadline.
const TIMEOUT: Duration = Duration::from_secs(30);

struct Case {
    /// Path relative to `examples/`, using `/` separators.
    file: &'static str,
    /// Program arguments, i.e. the `args: [Str]` of `main`.
    args: &'static [&'static str],
    /// Bytes written to stdin before it is closed.
    stdin: &'static str,
}

macro_rules! case {
    ($file:expr) => {
        Case {
            file: $file,
            args: &[],
            stdin: "",
        }
    };
    ($file:expr, args = $args:expr) => {
        Case {
            file: $file,
            args: $args,
            stdin: "",
        }
    };
    ($file:expr, stdin = $stdin:expr) => {
        Case {
            file: $file,
            args: &[],
            stdin: $stdin,
        }
    };
}

/// Examples whose stdout is deterministic and independent of the binary image.
const CASES: &[Case] = &[
    case!("adt.kn"),
    case!("async_channel.kn"),
    case!("async_parallel.kn"),
    case!("async_tasks.kn"),
    // `fn main(args)` examples: covered both without and with an argument, which
    // also checks that argv reaches the runtime identically in both backends.
    case!("base64.kn"),
    case!("base64.kn", args = &["Hello"]),
    case!("borrow.kn"),
    case!("borrow_dynamic.kn"),
    case!("borrow_mut.kn"),
    case!("borrow_nested.kn"),
    case!("borrow_split.kn"),
    case!("calculator.kn"),
    case!("calculator.kn", args = &["2 + 3 * (4 - 1)"]),
    case!("factorial.kn"),
    // Reads `examples/hello.kn` through a relative path; both runs use the
    // repository root as their working directory.
    case!("file_api.kn"),
    // These three write fixed file names under `TMPDIR`. Each run gets a fresh
    // TMPDIR (see the loop below), so they start from an empty directory and
    // cannot observe each other's writes.
    case!("file_stream.kn"),
    case!("file_write.kn"),
    case!("file_write_modes.kn"),
    case!("generic_impl.kn"),
    case!("generics.kn"),
    case!("hello.kn"),
    case!("hexdump.kn"),
    case!("hexdump.kn", stdin = "Hello"),
    case!("linear.kn"),
    case!("linear_loop.kn"),
    case!("linear_record.kn"),
    case!("logic_ancestor.kn"),
    case!("logic_features.kn"),
    case!("logic_grammar.kn"),
    case!("loops.kn"),
    case!("match.kn"),
    case!("modules.kn"),
    case!("native_adt.kn"),
    case!("native_arith.kn"),
    case!("native_hello.kn"),
    case!("native_strings.kn"),
    case!("nll.kn"),
    case!("numeric.kn"),
    case!("numeric_overload.kn"),
    case!("open_records.kn"),
    case!("option.kn"),
    case!("pipeline.kn"),
    case!("result.kn"),
    case!("return_ref.kn"),
    case!("shared_state.kn"),
    case!("stack_effects.kn"),
    case!("traits.kn"),
];

/// Examples that cannot be compared between the two backends. Each entry is the
/// record of a gap this test does not cover, so keep the reason specific.
const SKIPPED: &[(&str, &str)] = &[
    (
        "elf_patch.kn",
        "patches /proc/self/exe and prints the patched section offset, so stdout \
         depends on the binary image; the interpreter's image and the compiled ELF \
         differ by construction",
    ),
    (
        "network/echo_server.kn",
        "blocks in tcp_accept waiting for a client on 127.0.0.1:45678",
    ),
];

#[test]
fn interpreter_and_native_agree_on_every_case() {
    let root = repo_root();
    let examples = root.join("examples");
    let workdir = std::env::temp_dir().join(format!("skein-differential-{}", std::process::id()));
    fs::create_dir_all(&workdir).expect("create work dir");

    let mut failures = Vec::new();

    for case in CASES {
        let source = examples.join(case.file);
        let case_dir = workdir.join(sanitize(case.file));
        fs::create_dir_all(&case_dir).expect("create case dir");

        // A fresh TMPDIR per run, with a trailing slash because the file
        // examples concatenate it with the file name directly.
        let interpret_tmp = case_dir.join("tmp-interpreter");
        let native_tmp = case_dir.join("tmp-native");
        fs::create_dir_all(&interpret_tmp).expect("create interpreter tmp");
        fs::create_dir_all(&native_tmp).expect("create native tmp");

        let mut interpreter = Command::new(skn());
        interpreter
            .arg("run")
            .arg(&source)
            .args(case.args)
            .current_dir(&root)
            .env("TMPDIR", format!("{}/", interpret_tmp.display()));
        let interpreted = run(interpreter, case.stdin);

        let binary = case_dir.join("program");
        let mut build = Command::new(skn());
        build
            .arg("build")
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .current_dir(&root);
        let built = run(build, "");

        if !built.status.success() {
            failures.push(format!(
                "{}\n  the native backend failed to build it (exit {:?})\n  stderr: {}\n  \
                 if this feature is intentionally interpreter-only, move the case to \
                 SKIPPED with a reason",
                describe(case),
                built.status.code(),
                built.stderr.trim()
            ));
            continue;
        }

        let mut compiled = Command::new(&binary);
        compiled
            .args(case.args)
            .current_dir(&root)
            .env("TMPDIR", format!("{}/", native_tmp.display()));
        let native = run(compiled, case.stdin);

        if interpreted.status.code() != native.status.code() {
            failures.push(format!(
                "{}\n  exit codes differ: interpreter {:?}, native {:?}\n  \
                 interpreter stderr: {}\n  native stderr: {}",
                describe(case),
                interpreted.status.code(),
                native.status.code(),
                interpreted.stderr.trim(),
                native.stderr.trim()
            ));
            continue;
        }

        if interpreted.stdout != native.stdout {
            failures.push(format!(
                "{}\n  stdout differs at {}\n  interpreter:\n{}\n  native:\n{}",
                describe(case),
                first_difference(&interpreted.stdout, &native.stdout),
                indent(&interpreted.stdout),
                indent(&native.stdout)
            ));
        }
    }

    let _ = fs::remove_dir_all(&workdir);

    assert!(
        failures.is_empty(),
        "\n{} of {} differential cases disagree between the interpreter and the \
         native backend:\n\n{}\n",
        failures.len(),
        CASES.len(),
        failures.join("\n\n")
    );
}

/// Keeps [`CASES`] and [`SKIPPED`] honest: every example must be classified, and
/// every classification must still point at a real file.
#[test]
fn every_example_is_classified() {
    let examples = repo_root().join("examples");
    let mut found = Vec::new();
    collect_examples(&examples, &examples, &mut found);
    found.sort();

    assert!(
        !found.is_empty(),
        "no .kn files found under {}",
        examples.display()
    );

    for case in CASES {
        assert!(
            examples.join(case.file).is_file(),
            "CASES references a missing example: {}",
            case.file
        );
    }

    for (file, reason) in SKIPPED {
        assert!(
            examples.join(file).is_file(),
            "SKIPPED references a missing example: {file}"
        );
        assert!(
            !reason.trim().is_empty(),
            "SKIPPED entry {file} needs a reason"
        );
    }

    let unclassified: Vec<&String> = found
        .iter()
        .filter(|file| {
            !CASES.iter().any(|case| case.file == file.as_str())
                && !SKIPPED.iter().any(|(skipped, _)| skipped == &file.as_str())
        })
        .collect();

    assert!(
        unclassified.is_empty(),
        "these examples are not covered by the differential test; add each one to \
         CASES, or to SKIPPED with the reason it cannot be compared:\n{unclassified:#?}"
    );
}

struct Outcome {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

/// Runs a command with `stdin` written and closed, capturing both streams.
fn run(mut command: Command, stdin: &str) -> Outcome {
    let program = command.get_program().to_string_lossy().into_owned();

    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("cannot spawn {program}: {error}"));

    if let Some(mut pipe) = child.stdin.take() {
        // A program that exits without reading stdin closes the pipe first.
        let _ = pipe.write_all(stdin.as_bytes());
        drop(pipe);
    }

    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child
            .try_wait()
            .unwrap_or_else(|error| panic!("cannot wait for {program}: {error}"))
        {
            Some(_) => break,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{program} did not finish within {TIMEOUT:?}");
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }

    let output = child
        .wait_with_output()
        .unwrap_or_else(|error| panic!("cannot collect output from {program}: {error}"));

    Outcome {
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn skn() -> &'static str {
    env!("CARGO_BIN_EXE_skn")
}

fn collect_examples(dir: &Path, root: &Path, found: &mut Vec<String>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()));

    for entry in entries {
        let path = entry.expect("example entry").path();
        if path.is_dir() {
            collect_examples(&path, root, found);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("kn") {
            let relative = path.strip_prefix(root).expect("example below examples/");
            found.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn describe(case: &Case) -> String {
    let mut text = format!("examples/{}", case.file);
    if !case.args.is_empty() {
        text.push_str(&format!(" args {:?}", case.args));
    }
    if !case.stdin.is_empty() {
        text.push_str(&format!(" stdin {:?}", case.stdin));
    }
    text
}

fn first_difference(interpreted: &str, native: &str) -> String {
    for (index, (left, right)) in interpreted.lines().zip(native.lines()).enumerate() {
        if left != right {
            return format!("line {}: {left:?} vs {right:?}", index + 1);
        }
    }

    format!(
        "end of output: interpreter printed {} lines, native printed {} lines",
        interpreted.lines().count(),
        native.lines().count()
    )
}

fn indent(text: &str) -> String {
    if text.is_empty() {
        return "    <empty>".to_string();
    }

    text.lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn sanitize(path: &str) -> String {
    path.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect()
}

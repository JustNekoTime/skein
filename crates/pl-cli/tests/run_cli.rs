use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn pl_binary() -> &'static str {
    env!("CARGO_BIN_EXE_skn")
}

#[test]
fn runs_program_with_threads_flag() {
    let path = std::env::temp_dir().join(format!("pl_cli_threads_{}.kn", std::process::id()));
    fs::write(&path, "fn main() {\n  println(42)\n}\n").expect("write program");

    let output = Command::new(pl_binary())
        .args(["run", path.to_str().expect("path"), "--threads", "2"])
        .output()
        .expect("run pl");

    let _ = fs::remove_file(&path);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\n");
}

#[test]
fn runs_calculator_example_with_argument() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/calculator.kn");
    let output = Command::new(pl_binary())
        .args([
            "run",
            path.to_str().expect("calculator path"),
            "--threads",
            "2",
            "2 + 3 * (4 - 1)",
        ])
        .output()
        .expect("run calculator");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "2 + 3 * (4 - 1)\n11\n"
    );
}

#[test]
fn prints_version() {
    let output = Command::new(pl_binary())
        .arg("--version")
        .output()
        .expect("run pl --version");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with("skn "), "{stdout}");
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")), "{stdout}");
}

#[test]
fn runtime_errors_print_call_stack() {
    let path = std::env::temp_dir().join(format!("pl_cli_trace_{}.kn", std::process::id()));
    fs::write(
        &path,
        "fn inner() {\n  panic(\"boom\")\n}\nfn main() {\n  inner()\n}\n",
    )
    .expect("write program");
    let output = Command::new(pl_binary())
        .args(["run", path.to_str().expect("path")])
        .output()
        .expect("run pl");
    let _ = fs::remove_file(&path);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("runtime error[SKN0200]: panic: boom"),
        "{stderr}"
    );
    assert!(stderr.contains("call stack:"), "{stderr}");
    assert!(stderr.contains("at inner ("), "{stderr}");
    assert!(stderr.contains("at main ("), "{stderr}");
}

#[test]
fn diagnostics_show_span_and_suggestion() {
    let path = std::env::temp_dir().join(format!("pl_cli_diag_{}.kn", std::process::id()));
    fs::write(&path, "fn main() {\n  let x: Innt = 1\n}\n").expect("write program");
    let output = Command::new(pl_binary())
        .args(["check", path.to_str().expect("path")])
        .output()
        .expect("run pl check");
    let _ = fs::remove_file(&path);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(" --> "), "{stderr}");
    assert!(stderr.contains("^^^^"), "{stderr}");
    assert!(stderr.contains("did you mean `Int`"), "{stderr}");
    assert!(stderr.contains("error[SKN0101]:"), "{stderr}");
}

#[test]
fn run_check_reports_type_errors() {
    let path = std::env::temp_dir().join(format!("pl_cli_run_check_{}.kn", std::process::id()));
    fs::write(&path, "fn main() {\n  let x: Innt = 1\n  println(x)\n}\n").expect("write program");
    let output = Command::new(pl_binary())
        .args([
            "run",
            path.to_str().expect("path"),
            "--threads",
            "2",
            "--check",
        ])
        .output()
        .expect("run pl --check");
    let _ = fs::remove_file(&path);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown type `Innt`"), "{stderr}");
}

#[test]
fn interpreter_prints_output_before_exit() {
    let path = std::env::temp_dir().join(format!("pl_cli_exit_{}.kn", std::process::id()));
    fs::write(&path, "fn main() {\n  println(\"before\")\n  exit(7)\n}\n").expect("write program");
    let output = Command::new(pl_binary())
        .args(["run", path.to_str().expect("path")])
        .output()
        .expect("run pl");
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(7));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "before\n");
}

#[test]
fn reports_multiple_type_errors_with_codes() {
    let path = std::env::temp_dir().join(format!("pl_cli_multi_{}.kn", std::process::id()));
    fs::write(
        &path,
        "fn a() -> Int { \"x\" }\nfn b() -> Bool { 1 }\nfn main() {}\n",
    )
    .expect("write program");
    let output = Command::new(pl_binary())
        .args(["check", path.to_str().expect("path")])
        .output()
        .expect("run pl check");
    let _ = fs::remove_file(&path);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Both are type mismatches, and the code says so.
    assert_eq!(stderr.matches("error[SKN0102]:").count(), 2, "{stderr}");
    assert!(stderr.contains(" --> "), "{stderr}");
}

#[test]
fn reports_multiple_parse_errors_with_codes() {
    let path = std::env::temp_dir().join(format!("pl_cli_parse_multi_{}.kn", std::process::id()));
    fs::write(
        &path,
        "fn a() -> Int { 1 + }\nfn b() -> Int { 2 + }\nfn main() {}\n",
    )
    .expect("write program");
    let output = Command::new(pl_binary())
        .args(["check", path.to_str().expect("path")])
        .output()
        .expect("run pl check");
    let _ = fs::remove_file(&path);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.matches("error[SKN0002]:").count(), 2, "{stderr}");
}

#[test]
fn reports_multiple_statement_errors_with_codes() {
    let path = std::env::temp_dir().join(format!("pl_cli_stmt_multi_{}.kn", std::process::id()));
    fs::write(
        &path,
        "fn main() {\n  let a: Int = \"x\"\n  let b: Bool = 1\n  let c: Str = 2\n}\n",
    )
    .expect("write program");
    let output = Command::new(pl_binary())
        .args(["check", path.to_str().expect("path")])
        .output()
        .expect("run pl check");
    let _ = fs::remove_file(&path);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.matches("error[SKN0102]:").count(), 3, "{stderr}");
}

#[test]
fn check_short_and_json_formats_are_compact() {
    let path = std::env::temp_dir().join(format!("pl_cli_formats_{}.kn", std::process::id()));
    fs::write(&path, "fn main() {\n  let x: Innt = 1\n}\n").expect("write program");
    let path_str = path.to_str().expect("path");

    let short = Command::new(pl_binary())
        .args(["check", "--short", path_str])
        .output()
        .expect("run short check");
    let json = Command::new(pl_binary())
        .args(["check", "--json", path_str])
        .output()
        .expect("run json check");
    let _ = fs::remove_file(&path);

    assert!(!short.status.success());
    assert!(short.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&short.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(stderr.contains(":2:10: SKN0101:"), "{stderr}");
    assert!(stderr.contains("unknown type `Innt`"), "{stderr}");
    assert!(!stderr.contains(" --> "), "{stderr}");

    assert!(!json.status.success());
    assert!(json.stderr.is_empty());
    let stdout = String::from_utf8_lossy(&json.stdout);
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.contains("\"ok\":false"), "{stdout}");
    assert!(stdout.contains("\"code\":\"SKN0101\""), "{stdout}");
    assert!(stdout.contains("\"line\":2"), "{stdout}");
    assert!(stdout.contains("\"column\":10"), "{stdout}");
    assert!(stdout.contains("\"end_line\":2"), "{stdout}");
}

#[test]
fn check_json_reports_success_and_quiet_suppresses_summary() {
    let hello = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello.kn");
    let hello_str = hello.to_str().expect("hello path");

    let json = Command::new(pl_binary())
        .args(["check", "--json", hello_str])
        .output()
        .expect("run json check");
    assert!(json.status.success());
    let stdout = String::from_utf8_lossy(&json.stdout);
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.contains("\"ok\":true"), "{stdout}");
    assert!(stdout.contains("\"name\":\"main\""), "{stdout}");
    assert!(stdout.contains("\"signature\":\"() -> ()\""), "{stdout}");

    let quiet = Command::new(pl_binary())
        .args(["check", "--short", "--quiet", hello_str])
        .output()
        .expect("run quiet check");
    assert!(quiet.status.success());
    assert!(quiet.stdout.is_empty());
    assert!(quiet.stderr.is_empty());

    let effects = Command::new(pl_binary())
        .args(["check", "--short", "--effects", hello_str])
        .output()
        .expect("run short effects check");
    assert!(effects.status.success());
    let stdout = String::from_utf8_lossy(&effects.stdout);
    assert!(stdout.contains("main: () -> () |"), "{stdout}");
}

#[test]
fn doc_prints_builtin_signatures() {
    let one = Command::new(pl_binary())
        .args(["doc", "bytes_get"])
        .output()
        .expect("run doc bytes_get");
    assert!(one.status.success());
    assert_eq!(
        String::from_utf8_lossy(&one.stdout),
        "bytes_get: (&Bytes, Int) -> Int\n"
    );

    let all = Command::new(pl_binary())
        .args(["stdlib"])
        .output()
        .expect("run stdlib");
    assert!(all.status.success());
    let stdout = String::from_utf8_lossy(&all.stdout);
    assert!(stdout.lines().count() > 50, "{stdout}");
    assert!(
        stdout.contains("map: [T, U]([T], (T) -> U) -> [U]"),
        "{stdout}"
    );
    assert!(stdout.contains("sum: [T: Sum]([T]) -> T"), "{stdout}");

    let unknown = Command::new(pl_binary())
        .args(["doc", "bytes_gett"])
        .output()
        .expect("run doc unknown");
    assert!(!unknown.status.success());
    let stderr = String::from_utf8_lossy(&unknown.stderr);
    assert!(stderr.contains("unknown builtin `bytes_gett`"), "{stderr}");
    assert!(stderr.contains("did you mean `bytes_get`?"), "{stderr}");
}

#[test]
fn hexdump_reads_stdin() {
    use std::io::Write;
    use std::process::Stdio;

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/hexdump.kn");
    let mut child = Command::new(pl_binary())
        .args(["run", path.to_str().expect("hexdump path")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn pl run");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"Hello")
        .expect("write stdin");
    let output = child.wait_with_output().expect("wait pl run");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "00000000  48 65 6c 6c 6f                                    |Hello           |\n"
    );
}

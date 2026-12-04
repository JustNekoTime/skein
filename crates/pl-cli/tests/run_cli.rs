use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn pl_binary() -> &'static str {
    env!("CARGO_BIN_EXE_pl")
}

#[test]
fn runs_program_with_threads_flag() {
    let path = std::env::temp_dir().join(format!("pl_cli_threads_{}.pl", std::process::id()));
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
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/calculator.pl");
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

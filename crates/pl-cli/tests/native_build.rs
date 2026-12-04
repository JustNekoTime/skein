#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::path::PathBuf;
use std::process::Command;

#[test]
fn builds_and_runs_native_hello_via_cli() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = manifest.join("../../examples/native_hello.pl");
    let output =
        std::env::temp_dir().join(format!("pl_cli_native_hello_{}.elf", std::process::id()));

    let build = Command::new(env!("CARGO_BIN_EXE_pl"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .arg("--release")
        .output()
        .expect("run pl build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&output).output().expect("run native binary");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "hello, native pl\n");

    let _ = std::fs::remove_file(output);
}

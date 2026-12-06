#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::path::PathBuf;
use std::process::Command;

#[test]
fn builds_and_runs_native_hello_via_cli() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = manifest.join("../../examples/native_hello.kn");
    let output =
        std::env::temp_dir().join(format!("pl_cli_native_hello_{}.elf", std::process::id()));

    let build = Command::new(env!("CARGO_BIN_EXE_skn"))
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
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "hello, native skein\n"
    );

    let _ = std::fs::remove_file(output);
}

#[test]
fn native_panic_backtrace_has_source_names_via_cli() {
    let source =
        std::env::temp_dir().join(format!("pl_cli_native_panic_{}.kn", std::process::id()));
    let output =
        std::env::temp_dir().join(format!("pl_cli_native_panic_{}.elf", std::process::id()));
    std::fs::write(
        &source,
        "fn inner() -> Int {\n  panic(\"boom\")\n}\n\
         fn middle() -> Int {\n  inner()\n}\n\
         fn main() {\n  println(middle())\n}\n",
    )
    .expect("write program");

    let build = Command::new(env!("CARGO_BIN_EXE_skn"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .output()
        .expect("run pl build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&output).output().expect("run native binary");
    let stderr = String::from_utf8_lossy(&run.stderr);
    let source_path = source.to_str().expect("source path");
    assert_eq!(run.status.code(), Some(101));
    assert!(stderr.contains("boom"), "{stderr}");
    assert!(
        stderr.contains(&format!("inner ({source_path}:1:1)")),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("middle ({source_path}:4:1)")),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("main ({source_path}:7:1)")),
        "{stderr}"
    );

    let _ = std::fs::remove_file(source);
    let _ = std::fs::remove_file(output);
}

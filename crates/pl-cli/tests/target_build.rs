#![cfg(any(target_os = "linux", target_os = "android"))]

use std::fs;
use std::process::Command;

fn build_target(target: &str) -> Vec<u8> {
    let source =
        std::env::temp_dir().join(format!("pl_cli_target_{target}_{}.kn", std::process::id()));
    let output =
        std::env::temp_dir().join(format!("pl_cli_target_{target}_{}.elf", std::process::id()));
    fs::write(&source, "fn main() {\n  println(\"target\")\n}\n").expect("write source");
    let build = Command::new(env!("CARGO_BIN_EXE_skn"))
        .arg("build")
        .arg(&source)
        .arg("--target")
        .arg(target)
        .arg("-o")
        .arg(&output)
        .output()
        .expect("run skn build");
    let _ = fs::remove_file(&source);
    assert!(
        build.status.success(),
        "build --target {target} failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let elf = fs::read(&output).expect("read elf");
    let _ = fs::remove_file(&output);
    elf
}

fn machine(elf: &[u8]) -> u16 {
    assert!(elf.starts_with(b"\x7fELF"), "not an ELF file");
    u16::from_le_bytes([elf[18], elf[19]])
}

#[test]
fn builds_native_elf_for_every_supported_target() {
    assert_eq!(machine(&build_target("x86_64")), 62);
    assert_eq!(machine(&build_target("aarch64")), 183);
}

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "pl_cli_project_{label}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("create temp dir");
    path
}

fn skn() -> Command {
    Command::new(env!("CARGO_BIN_EXE_skn"))
}

fn run_in(directory: &Path, args: &[&str]) -> Output {
    skn()
        .current_dir(directory)
        .args(args)
        .output()
        .expect("run skn")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn init_build_run_and_clean_a_project() {
    let root = temp_dir("basic");
    let init = run_in(&root, &["init", "demo"]);
    assert!(init.status.success(), "{}", stderr(&init));

    let project = root.join("demo");
    assert!(project.join("skein.skn").is_file());
    assert!(project.join("src/main.kn").is_file());
    assert!(project.join(".gitignore").is_file());
    let manifest = fs::read_to_string(project.join("skein.skn")).expect("manifest");
    assert!(manifest.contains("name: \"demo\""));

    let build = run_in(&project, &["build"]);
    assert!(build.status.success(), "{}", stderr(&build));
    assert!(stdout(&build).contains("build ok: out/bin/demo"));
    let binary = project.join("out/bin/demo");
    assert!(binary.is_file());

    let native = Command::new(&binary).output().expect("run built binary");
    assert!(native.status.success());
    assert_eq!(String::from_utf8_lossy(&native.stdout), "hello, skein\n");

    let run = run_in(&project, &["build", "run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert!(stdout(&run).contains("hello, skein"));

    let check = run_in(&project, &["check"]);
    assert!(check.status.success(), "{}", stderr(&check));
    assert!(stdout(&check).contains("check ok"));

    let build_check = run_in(&project, &["build", "check", "--effects"]);
    assert!(build_check.status.success(), "{}", stderr(&build_check));
    assert!(stdout(&build_check).contains("effect:"));

    let clean = run_in(&project, &["clean"]);
    assert!(clean.status.success(), "{}", stderr(&clean));
    assert!(!project.join("out").exists());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn discovers_the_project_from_a_nested_directory() {
    let root = temp_dir("nested");
    let init = run_in(&root, &["init", "demo"]);
    assert!(init.status.success(), "{}", stderr(&init));

    let nested = root.join("demo/src/nested");
    fs::create_dir_all(&nested).expect("nested dir");
    let build = run_in(&nested, &["build"]);
    assert!(build.status.success(), "{}", stderr(&build));
    assert!(root.join("demo/out/bin/demo").is_file());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn passes_arguments_after_the_separator() {
    let root = temp_dir("args");
    let init = run_in(&root, &["init", "args"]);
    assert!(init.status.success(), "{}", stderr(&init));
    let project = root.join("args");
    fs::write(
        project.join("src/main.kn"),
        "fn main(args: [Str]) {\n  if len(args) > 0 {\n    println(args[0])\n  } else {\n    println(\"no args\")\n  }\n}\n",
    )
    .expect("write entry");

    let native = run_in(&project, &["build", "run", "--", "hello"]);
    assert!(native.status.success(), "{}", stderr(&native));
    assert!(stdout(&native).contains("hello"));

    let interpreted = run_in(&project, &["run", "--", "hello"]);
    assert!(interpreted.status.success(), "{}", stderr(&interpreted));
    assert!(stdout(&interpreted).contains("hello"));

    let empty = run_in(&project, &["run"]);
    assert!(empty.status.success(), "{}", stderr(&empty));
    assert!(stdout(&empty).contains("no args"));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn supports_custom_entry_and_output_paths() {
    let root = temp_dir("custom");
    let project = root.join("custom");
    fs::create_dir_all(project.join("app")).expect("app dir");
    fs::write(
        project.join("skein.skn"),
        "%{\n  name: \"custom-app\",\n  version: \"1.2.3\",\n  entry: \"app/main.kn\",\n  output: \"build\",\n}\n",
    )
    .expect("manifest");
    fs::write(
        project.join("app/main.kn"),
        "fn main() {\n  println(\"custom layout\")\n}\n",
    )
    .expect("entry");

    let build = run_in(&project, &["build"]);
    assert!(build.status.success(), "{}", stderr(&build));
    assert!(stdout(&build).contains("build ok: build/bin/custom-app"));
    assert!(project.join("build/bin/custom-app").is_file());

    let run = run_in(&project, &["build", "run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert!(stdout(&run).contains("custom layout"));

    let clean = run_in(&project, &["clean"]);
    assert!(clean.status.success(), "{}", stderr(&clean));
    assert!(!project.join("build").exists());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn reports_manifest_errors_with_a_stable_code() {
    let root = temp_dir("invalid");
    let project = root.join("bad");
    fs::create_dir_all(project.join("src")).expect("src dir");
    fs::write(
        project.join("skein.skn"),
        "%{\n  name: \"bad\",\n  entry: 42,\n}\n",
    )
    .expect("manifest");
    fs::write(project.join("src/main.kn"), "fn main() {}\n").expect("entry");

    let build = run_in(&project, &["build"]);
    assert!(!build.status.success());
    let errors = stderr(&build);
    assert!(errors.contains("error[SKN0400]"), "{errors}");
    assert!(errors.contains("`entry` must be a string"), "{errors}");
    assert!(errors.contains("skein.skn:3:10"), "{errors}");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn supports_quiet_builds_and_check_formats_in_projects() {
    let root = temp_dir("quiet");
    let init = run_in(&root, &["init", "demo"]);
    assert!(init.status.success(), "{}", stderr(&init));
    let project = root.join("demo");

    let build = run_in(&project, &["build", "--quiet"]);
    assert!(build.status.success(), "{}", stderr(&build));
    assert!(stdout(&build).is_empty(), "{}", stdout(&build));
    assert!(project.join("out/bin/demo").is_file());

    let run = run_in(&project, &["build", "run", "--quiet"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "hello, skein\n");

    let short = run_in(&project, &["build", "check", "--short"]);
    assert!(short.status.success(), "{}", stderr(&short));
    assert_eq!(stdout(&short), "check ok: 1 functions\n");

    let json = run_in(&project, &["build", "check", "--json"]);
    assert!(json.status.success(), "{}", stderr(&json));
    let json_stdout = stdout(&json);
    assert_eq!(json_stdout.lines().count(), 1, "{json_stdout}");
    assert!(json_stdout.contains("\"ok\":true"), "{json_stdout}");
    assert!(json_stdout.contains("\"name\":\"main\""), "{json_stdout}");

    let invalid = run_in(&project, &["build", "install", "--json"]);
    assert!(!invalid.status.success());
    assert!(
        stderr(&invalid).contains("--short/--json is only valid"),
        "{}",
        stderr(&invalid)
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn refuses_to_overwrite_an_existing_project() {
    let root = temp_dir("overwrite");
    let first = run_in(&root, &["init", "demo"]);
    assert!(first.status.success(), "{}", stderr(&first));
    let second = run_in(&root, &["init", "demo"]);
    assert!(!second.status.success());
    assert!(stderr(&second).contains("already contains"));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn file_mode_still_works() {
    let root = temp_dir("file_mode");
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let hello = examples.join("hello.kn");
    let native_hello = examples.join("native_hello.kn");
    let output = root.join("hello-native");

    let build = skn()
        .args(["build", native_hello.to_str().expect("path"), "-o"])
        .arg(&output)
        .output()
        .expect("build file");
    assert!(build.status.success(), "{}", stderr(&build));
    let run = Command::new(&output).output().expect("run built file");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "hello, native skein\n"
    );

    let interpreted = skn()
        .args(["run", hello.to_str().expect("path")])
        .output()
        .expect("run file");
    assert!(interpreted.status.success(), "{}", stderr(&interpreted));
    assert_eq!(
        String::from_utf8_lossy(&interpreted.stdout),
        "hello, skein\n"
    );

    let _ = fs::remove_dir_all(root);
}

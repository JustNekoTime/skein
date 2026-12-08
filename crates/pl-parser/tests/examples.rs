use std::fs;
use std::path::{Path, PathBuf};

/// Collect every `.kn` file under `dir`, descending into subdirectories.
fn collect_examples(dir: &Path, found: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()));

    for entry in entries {
        let path = entry.expect("example entry").path();
        if path.is_dir() {
            collect_examples(&path, found);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("kn") {
            found.push(path);
        }
    }
}

#[test]
fn every_example_parses() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut examples = Vec::new();
    collect_examples(&root, &mut examples);
    examples.sort();

    assert!(!examples.is_empty(), "no .kn examples found");

    for path in &examples {
        let source = fs::read_to_string(path).expect("read example");
        pl_parser::parse_source(&source)
            .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
    }
}

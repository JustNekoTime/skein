use std::fs;
use std::path::PathBuf;

#[test]
fn every_example_parses() {
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let entries = fs::read_dir(&examples).expect("examples directory");

    let mut checked = 0;
    for entry in entries {
        let path = entry.expect("example entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("pl") {
            continue;
        }

        let source = fs::read_to_string(&path).expect("read example");
        pl_parser::parse_source(&source)
            .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
        checked += 1;
    }

    assert!(checked > 0, "no .pl examples found");
}

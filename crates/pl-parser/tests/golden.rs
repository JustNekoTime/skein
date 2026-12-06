use std::path::Path;

fn normalize_spans(mut text: String) -> String {
    while let Some(start) = text.find("Span {") {
        let Some(end) = text[start..].find('}').map(|offset| start + offset) else {
            break;
        };
        text.replace_range(start..=end, "Span");
    }
    text
}

#[test]
fn golden_grammar_ast() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source =
        std::fs::read_to_string(root.join("tests/golden/grammar.kn")).expect("read golden grammar");
    let program = pl_parser::parse_source(&source).expect("parse golden grammar");
    let actual = normalize_spans(format!("{program:#?}"));
    let golden = root.join("tests/golden/grammar.ast");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&golden, &actual).expect("write golden ast");
    }
    let expected = std::fs::read_to_string(&golden).expect("read golden ast");
    assert_eq!(actual, expected);
}

#[test]
fn all_examples_parse() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples = root.parent().unwrap().parent().unwrap().join("examples");
    let mut checked = 0;
    for entry in std::fs::read_dir(&examples).expect("read examples") {
        let path = entry.expect("example entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("kn") {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("read example");
        pl_parser::parse_source(&source)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        checked += 1;
    }
    assert!(checked > 0, "no examples parsed");
}

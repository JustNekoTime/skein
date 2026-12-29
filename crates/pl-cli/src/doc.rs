// ---------------------------------------------------------------------------
// Built-in documentation
// ---------------------------------------------------------------------------

use std::process::ExitCode;

use crate::usage;

pub(crate) fn run_doc(args: &[String]) -> ExitCode {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--help" | "-h"))
    {
        print_doc_usage();
        return ExitCode::SUCCESS;
    }
    if args.len() > 1 {
        return usage("doc accepts at most one builtin name");
    }

    let docs = pl_types::builtin_docs();
    if let Some(name) = args.first() {
        if let Some(doc) = docs.iter().find(|doc| doc.name == *name) {
            println!("{}: {}", doc.name, doc.signature);
            return ExitCode::SUCCESS;
        }
        eprintln!("error: unknown builtin `{name}`");
        if let Some(hint) = closest_name(&docs, name) {
            eprintln!("hint: did you mean `{hint}`?");
        }
        eprintln!("hint: run `skn doc` to list all builtins");
        return ExitCode::FAILURE;
    }

    for doc in docs {
        println!("{}: {}", doc.name, doc.signature);
    }
    ExitCode::SUCCESS
}

fn print_doc_usage() {
    eprintln!("usage: skn doc [builtin]");
    eprintln!();
    eprintln!(
        "Print built-in function signatures from the type checker (`skn stdlib` is an alias)."
    );
    eprintln!("With no name, list every builtin.");
}

fn closest_name<'a>(docs: &'a [pl_types::BuiltinDoc], needle: &str) -> Option<&'a str> {
    let mut best: Option<(&str, usize)> = None;
    for doc in docs {
        let distance = levenshtein(needle, &doc.name);
        if best.is_none_or(|(_, current)| distance < current) {
            best = Some((&doc.name, distance));
        }
    }
    match best {
        Some((name, distance)) if distance <= 2 => Some(name),
        _ => None,
    }
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current.push(
                (previous[j + 1] + 1)
                    .min(current[j] + 1)
                    .min(previous[j] + cost),
            );
        }
        previous = current;
    }
    previous[b.len()]
}

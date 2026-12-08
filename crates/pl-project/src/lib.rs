//! Project discovery and the `skein.skn` manifest.
//!
//! A Skein project is a directory containing a `skein.skn` file. The
//! manifest is a single Skein record literal, so the same lexer and parser
//! that handle source files also handle project configuration.
//!
//! ```text
//! %{
//!   name: "hello",
//!   version: "0.1.0",
//!   entry: "src/main.kn",
//! }
//! ```
//!
//! The manifest is deliberately small: a name, a version, an entry file,
//! an output directory, and an optional description. More fields can be
//! added without changing the file format.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use pl_ast::Expr;
use pl_lexer::Span;

/// Canonical manifest file name.
pub const MANIFEST_NAME: &str = "skein.skn";
/// Default source file used by a new project.
pub const DEFAULT_ENTRY: &str = "src/main.kn";
/// Default directory for build artifacts.
pub const DEFAULT_OUTPUT: &str = "out";
/// Default project version.
pub const DEFAULT_VERSION: &str = "0.1.0";
/// Stable diagnostic code for manifest errors.
pub const MANIFEST_CODE: &str = "SKN0400";

/// Parsed `skein.skn` manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub entry: PathBuf,
    pub output: PathBuf,
    pub description: Option<String>,
    pub span: Span,
}

/// A problem in a manifest, with the span of the offending value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError {
    pub code: &'static str,
    pub message: String,
    pub span: Span,
}

impl ManifestError {
    fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            code: MANIFEST_CODE,
            message: message.into(),
            span,
        }
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ManifestError {}

impl Manifest {
    /// Parse a manifest from source text.
    pub fn parse(source: &str) -> Result<Self, ManifestError> {
        let expression = pl_parser::parse_expression_source(source)
            .map_err(|error| ManifestError::new(error.message, error.span))?;

        let Expr::Record { fields, span } = expression else {
            return Err(ManifestError::new(
                "a manifest must be a record literal: `%{ ... }`",
                expression.span(),
            ));
        };

        let mut name = None;
        let mut version = None;
        let mut entry = None;
        let mut output = None;
        let mut description = None;

        for (key, value) in fields {
            match key.name.as_str() {
                "name" => {
                    reject_duplicate(&name, &key)?;
                    name = Some(string_value(&value, "name")?);
                }
                "version" => {
                    reject_duplicate(&version, &key)?;
                    version = Some(string_value(&value, "version")?);
                }
                "entry" => {
                    reject_duplicate(&entry, &key)?;
                    entry = Some(path_value(&value, "entry")?);
                }
                "output" => {
                    reject_duplicate(&output, &key)?;
                    output = Some(path_value(&value, "output")?);
                }
                "description" => {
                    reject_duplicate(&description, &key)?;
                    description = Some(string_value(&value, "description")?);
                }
                other => {
                    return Err(ManifestError::new(
                        format!(
                            "unknown manifest field `{other}`; expected `name`, `version`, \
                             `entry`, `output`, or `description`"
                        ),
                        key.span,
                    ));
                }
            }
        }

        let name = name.ok_or_else(|| {
            ManifestError::new("manifest is missing the required field `name`", span)
        })?;
        validate_name(&name, span)?;
        let version = version.unwrap_or_else(|| DEFAULT_VERSION.to_string());
        if version.is_empty() {
            return Err(ManifestError::new("`version` must not be empty", span));
        }

        let output = output.unwrap_or_else(|| PathBuf::from(DEFAULT_OUTPUT));
        if output == Path::new(".") {
            return Err(ManifestError::new(
                "`output` must name a directory below the project root",
                span,
            ));
        }

        Ok(Self {
            name,
            version,
            entry: entry.unwrap_or_else(|| PathBuf::from(DEFAULT_ENTRY)),
            output,
            description,
            span,
        })
    }
}

fn reject_duplicate<T>(seen: &Option<T>, key: &pl_ast::Ident) -> Result<(), ManifestError> {
    if seen.is_some() {
        return Err(ManifestError::new(
            format!("duplicate manifest field `{}`", key.name),
            key.span,
        ));
    }
    Ok(())
}

fn string_value(value: &Expr, field: &str) -> Result<String, ManifestError> {
    match value {
        Expr::Str { value, .. } => Ok(value.clone()),
        other => Err(ManifestError::new(
            format!("`{field}` must be a string"),
            other.span(),
        )),
    }
}

fn path_value(value: &Expr, field: &str) -> Result<PathBuf, ManifestError> {
    let raw = string_value(value, field)?;
    let path = Path::new(&raw);
    if path.as_os_str().is_empty() {
        return Err(ManifestError::new(
            format!("`{field}` must not be empty"),
            value.span(),
        ));
    }
    if path.is_absolute() {
        return Err(ManifestError::new(
            format!("`{field}` must be a relative path"),
            value.span(),
        ));
    }
    if path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err(ManifestError::new(
            format!("`{field}` must stay inside the project directory"),
            value.span(),
        ));
    }
    Ok(path.to_path_buf())
}

fn validate_name(name: &str, span: Span) -> Result<(), ManifestError> {
    if name.is_empty() {
        return Err(ManifestError::new("`name` must not be empty", span));
    }
    if name.len() > 64 {
        return Err(ManifestError::new("`name` must be at most 64 bytes", span));
    }
    if name.starts_with('-') {
        return Err(ManifestError::new("`name` must not start with `-`", span));
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(ManifestError::new(
            "`name` may only contain ASCII letters, digits, `-`, and `_`",
            span,
        ));
    }
    Ok(())
}

/// Loaded project: the manifest plus its root directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub root: PathBuf,
    pub manifest_path: PathBuf,
    pub manifest: Manifest,
}

/// Failure while discovering or loading a project.
#[derive(Debug)]
pub enum ProjectError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Manifest {
        path: PathBuf,
        source: String,
        error: ManifestError,
    },
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "failed to read `{}`: {source}", path.display())
            }
            Self::Manifest { path, error, .. } => {
                write!(f, "{}: {error}", path.display())
            }
        }
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Manifest { error, .. } => Some(error),
        }
    }
}

impl Project {
    /// Walk from `start` (inclusive) up to the filesystem root and load the
    /// nearest `skein.skn`. Returns `Ok(None)` when no manifest is found.
    pub fn discover(start: &Path) -> Result<Option<Self>, ProjectError> {
        let mut directory = fs::canonicalize(start).map_err(|error| ProjectError::Io {
            path: start.to_path_buf(),
            source: error,
        })?;
        if directory.is_file() {
            directory.pop();
        }

        loop {
            let candidate = directory.join(MANIFEST_NAME);
            if candidate.is_file() {
                return Self::load(&candidate).map(Some);
            }
            if !directory.pop() {
                return Ok(None);
            }
        }
    }

    /// Load a project from a manifest path.
    pub fn load(manifest_path: &Path) -> Result<Self, ProjectError> {
        let source = fs::read_to_string(manifest_path).map_err(|error| ProjectError::Io {
            path: manifest_path.to_path_buf(),
            source: error,
        })?;
        let manifest = Manifest::parse(&source).map_err(|error| ProjectError::Manifest {
            path: manifest_path.to_path_buf(),
            source,
            error,
        })?;
        let root = manifest_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        Ok(Self {
            root,
            manifest_path: manifest_path.to_path_buf(),
            manifest,
        })
    }

    /// Absolute or root-relative path to the source entry file.
    pub fn entry_path(&self) -> PathBuf {
        self.root.join(&self.manifest.entry)
    }

    /// Directory for generated artifacts.
    pub fn output_dir(&self) -> PathBuf {
        self.root.join(&self.manifest.output)
    }

    /// Directory that contains the installed executable.
    pub fn bin_dir(&self) -> PathBuf {
        self.output_dir().join("bin")
    }

    /// Path of the executable produced by `skn build`.
    pub fn binary_path(&self) -> PathBuf {
        self.bin_dir().join(&self.manifest.name)
    }

    /// Future build cache directory. It is cleaned together with `out`.
    pub fn cache_dir(&self) -> PathBuf {
        self.root.join(".skein-cache")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("pl_project_{label}_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        path
    }

    fn manifest(name: &str) -> String {
        format!(
            r#"%{{
  name: "{name}",
  version: "0.1.0",
  entry: "src/main.kn",
}}
"#
        )
    }

    #[test]
    fn parses_manifest_with_defaults() {
        let parsed = Manifest::parse(r#"%{ name: "hello" }"#).expect("parse manifest");
        assert_eq!(parsed.name, "hello");
        assert_eq!(parsed.version, DEFAULT_VERSION);
        assert_eq!(parsed.entry, PathBuf::from(DEFAULT_ENTRY));
        assert_eq!(parsed.output, PathBuf::from(DEFAULT_OUTPUT));
        assert_eq!(parsed.description, None);
    }

    #[test]
    fn parses_custom_fields() {
        let parsed = Manifest::parse(
            r#"%{
  name: "hexdump",
  version: "1.2.3",
  entry: "app/main.kn",
  output: "build",
  description: "A tiny hexdump",
}"#,
        )
        .expect("parse manifest");
        assert_eq!(parsed.name, "hexdump");
        assert_eq!(parsed.version, "1.2.3");
        assert_eq!(parsed.entry, PathBuf::from("app/main.kn"));
        assert_eq!(parsed.output, PathBuf::from("build"));
        assert_eq!(parsed.description.as_deref(), Some("A tiny hexdump"));
    }

    #[test]
    fn rejects_unknown_fields() {
        let error = Manifest::parse(r#"%{ name: "hello", dependencies: [] }"#).unwrap_err();
        assert!(error.message.contains("unknown manifest field"));
        assert_eq!(error.code, MANIFEST_CODE);
    }

    #[test]
    fn rejects_duplicate_fields() {
        let error = Manifest::parse(r#"%{ name: "a", name: "b" }"#).unwrap_err();
        assert!(error.message.contains("duplicate manifest field `name`"));
    }

    #[test]
    fn rejects_invalid_names() {
        for name in ["", "-hello", "hello/world", "hello world"] {
            let error = Manifest::parse(&format!(r#"%{{ name: "{name}" }}"#)).unwrap_err();
            assert!(!error.message.is_empty());
        }
    }

    #[test]
    fn rejects_paths_outside_the_project() {
        let absolute = Manifest::parse(r#"%{ name: "hello", entry: "/etc/passwd" }"#).unwrap_err();
        assert!(absolute.message.contains("relative path"));

        let parent = Manifest::parse(r#"%{ name: "hello", entry: "../outside.kn" }"#).unwrap_err();
        assert!(parent.message.contains("inside the project"));
    }

    #[test]
    fn rejects_non_record_manifests() {
        let error = Manifest::parse(r#""hello""#).unwrap_err();
        assert!(error.message.contains("record literal"));
    }

    #[test]
    fn discovers_nearest_manifest_from_nested_directory() {
        let root = temp_dir("discover");
        let nested = root.join("src").join("nested");
        fs::create_dir_all(&nested).expect("nested dir");
        fs::write(root.join(MANIFEST_NAME), manifest("hello")).expect("manifest");
        fs::create_dir_all(root.join("src")).expect("src dir");
        fs::write(root.join("src/main.kn"), "fn main() {}\n").expect("entry");

        let project = Project::discover(&nested)
            .expect("discover project")
            .expect("project exists");
        // `discover` canonicalises: on Android `/data/data/...` is a symlink to
        // `/data/user/0/...`, and on macOS `/tmp` is `/private/tmp`.
        let canonical_root = fs::canonicalize(&root).expect("canonical root");
        assert_eq!(project.root, canonical_root);
        assert_eq!(project.manifest.name, "hello");
        assert_eq!(project.entry_path(), canonical_root.join("src/main.kn"));
        assert_eq!(project.binary_path(), canonical_root.join("out/bin/hello"));
        assert_eq!(project.cache_dir(), canonical_root.join(".skein-cache"));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn returns_none_when_no_manifest_exists() {
        let root = temp_dir("missing");
        assert!(Project::discover(&root).expect("discover").is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn loads_invalid_manifest_without_panicking() {
        let root = temp_dir("invalid");
        let path = root.join(MANIFEST_NAME);
        fs::write(&path, "%{ name: 42 }").expect("manifest");
        let error = Project::load(&path).unwrap_err();
        match error {
            ProjectError::Manifest { error, .. } => {
                assert!(error.message.contains("must be a string"));
            }
            other => panic!("unexpected error: {other}"),
        }
        let _ = fs::remove_dir_all(root);
    }
}

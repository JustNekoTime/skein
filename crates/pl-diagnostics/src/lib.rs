//! Shared diagnostics for every stage of the toolchain.
//!
//! The lexer, the parser, the type checker, the interpreter and the project
//! loader all report the same thing: a message, a source span and a stable code.
//! They used to carry three separate copies of that struct, each with its own
//! hard-coded code string, so a message could not be looked up, filtered or
//! translated by its code.
//!
//! Codes are part of the public interface — they appear in `skn` output, in
//! editor integrations and in tests — so a code must never be reused for a
//! different meaning. Adding a variant is cheap; renaming one is not.

use std::fmt;

/// A byte range in a source file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// An empty span at `at`, for diagnostics without a better position.
    pub const fn empty(at: usize) -> Self {
        Self { start: at, end: at }
    }

    /// Number of bytes the span covers.
    pub const fn len(self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// True when the span covers no bytes.
    pub const fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Smallest span covering both.
    pub fn join(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

/// Stable diagnostic codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// The lexer rejected the input.
    Lex,
    /// The parser rejected the input.
    Parse,
    /// The type checker found a problem it has no more specific code for.
    Type,
    /// A value's type does not match what the context needs.
    TypeMismatch,
    /// A call, pattern or literal has the wrong number of parts.
    Arity,
    /// A linear value was moved, borrowed twice, or used after a move.
    Linearity,
    /// A stack effect or pipeline does not line up.
    Effect,
    /// A `match` is not exhaustive or a pattern cannot match.
    Pattern,
    /// The type checker could not resolve a name.
    UnknownName,
    /// The type checker saw an unknown attribute.
    UnknownAttribute,
    /// The type checker saw an attribute that does not match the type.
    AttributeMismatch,
    /// A declaration collides with one that already exists.
    Duplicate,
    /// A name exists but is not visible from this module.
    Visibility,
    /// A declaration is malformed or uses a form the compiler does not support.
    Declaration,
    /// A logic clause is ill-formed (`is`/`not`/`?` variables).
    LogicClause,
    /// A required trait bound is missing (`Show`, `Send`, a user trait).
    TraitBound,
    /// The checker could not infer enough to continue.
    Inference,
    /// The interpreter failed at run time.
    Runtime,
    /// Solving a logic query failed.
    Logic,
    /// Native code generation failed.
    Codegen,
    /// A project manifest is invalid.
    Manifest,
}

impl ErrorCode {
    /// The wire form, e.g. `SKN0101`.
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorCode::Lex => "SKN0001",
            ErrorCode::Parse => "SKN0002",
            ErrorCode::Type => "SKN0100",
            ErrorCode::TypeMismatch => "SKN0102",
            ErrorCode::Arity => "SKN0103",
            ErrorCode::Linearity => "SKN0104",
            ErrorCode::Effect => "SKN0107",
            ErrorCode::Pattern => "SKN0108",
            ErrorCode::UnknownName => "SKN0101",
            ErrorCode::UnknownAttribute => "SKN0105",
            ErrorCode::AttributeMismatch => "SKN0106",
            ErrorCode::Duplicate => "SKN0109",
            ErrorCode::Visibility => "SKN0110",
            ErrorCode::Declaration => "SKN0111",
            ErrorCode::LogicClause => "SKN0112",
            ErrorCode::TraitBound => "SKN0113",
            ErrorCode::Inference => "SKN0114",
            ErrorCode::Runtime => "SKN0200",
            ErrorCode::Logic => "SKN0300",
            ErrorCode::Codegen => "SKN0301",
            ErrorCode::Manifest => "SKN0400",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Compare a code with its wire form, so tests can write `code == "SKN0101"`.
impl PartialEq<&str> for ErrorCode {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<ErrorCode> for &str {
    fn eq(&self, other: &ErrorCode) -> bool {
        *self == other.as_str()
    }
}

/// A diagnostic: what went wrong, where, and under which code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: ErrorCode,
    pub message: String,
    pub span: Span,
}

impl Diagnostic {
    pub fn new(code: ErrorCode, message: impl Into<String>, span: Span) -> Self {
        Self {
            code,
            message: message.into(),
            span,
        }
    }

    pub fn lex(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Lex, message, span)
    }

    pub fn parse(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Parse, message, span)
    }

    /// A type error without a more specific code (`type` is a keyword, hence the
    /// longer name).
    pub fn type_error(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Type, message, span)
    }

    pub fn type_mismatch(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::TypeMismatch, message, span)
    }

    pub fn arity(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Arity, message, span)
    }

    pub fn linearity(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Linearity, message, span)
    }

    pub fn effect(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Effect, message, span)
    }

    pub fn pattern(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Pattern, message, span)
    }

    pub fn unknown_name(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::UnknownName, message, span)
    }

    pub fn duplicate(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Duplicate, message, span)
    }

    pub fn visibility(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Visibility, message, span)
    }

    pub fn declaration(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Declaration, message, span)
    }

    pub fn logic_clause(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::LogicClause, message, span)
    }

    pub fn trait_bound(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::TraitBound, message, span)
    }

    pub fn inference(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Inference, message, span)
    }

    pub fn unknown_attribute(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::UnknownAttribute, message, span)
    }

    pub fn attribute_mismatch(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::AttributeMismatch, message, span)
    }

    pub fn manifest(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorCode::Manifest, message, span)
    }

    /// Replace the code with a more specific one.
    pub fn with_code(mut self, code: ErrorCode) -> Self {
        self.code = code;
        self
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Diagnostic {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_stable() {
        // These strings are printed by `skn` and asserted by the test suite;
        // changing one breaks users, so it has to be a deliberate edit here.
        assert_eq!(ErrorCode::Lex.as_str(), "SKN0001");
        assert_eq!(ErrorCode::Parse.as_str(), "SKN0002");
        assert_eq!(ErrorCode::Type.as_str(), "SKN0100");
        assert_eq!(ErrorCode::UnknownName.as_str(), "SKN0101");
        assert_eq!(ErrorCode::TypeMismatch.as_str(), "SKN0102");
        assert_eq!(ErrorCode::Arity.as_str(), "SKN0103");
        assert_eq!(ErrorCode::Linearity.as_str(), "SKN0104");
        assert_eq!(ErrorCode::UnknownAttribute.as_str(), "SKN0105");
        assert_eq!(ErrorCode::AttributeMismatch.as_str(), "SKN0106");
        assert_eq!(ErrorCode::Effect.as_str(), "SKN0107");
        assert_eq!(ErrorCode::Pattern.as_str(), "SKN0108");
        assert_eq!(ErrorCode::Duplicate.as_str(), "SKN0109");
        assert_eq!(ErrorCode::Visibility.as_str(), "SKN0110");
        assert_eq!(ErrorCode::Declaration.as_str(), "SKN0111");
        assert_eq!(ErrorCode::LogicClause.as_str(), "SKN0112");
        assert_eq!(ErrorCode::TraitBound.as_str(), "SKN0113");
        assert_eq!(ErrorCode::Inference.as_str(), "SKN0114");
        assert_eq!(ErrorCode::Runtime.as_str(), "SKN0200");
        assert_eq!(ErrorCode::Logic.as_str(), "SKN0300");
        assert_eq!(ErrorCode::Codegen.as_str(), "SKN0301");
        assert_eq!(ErrorCode::Manifest.as_str(), "SKN0400");
    }

    #[test]
    fn codes_compare_with_their_wire_form() {
        assert!(ErrorCode::UnknownName == "SKN0101");
        assert!("SKN0101" == ErrorCode::UnknownName);
        assert!(ErrorCode::UnknownName != "SKN0100");
        assert_eq!(ErrorCode::Runtime.to_string(), "SKN0200");
    }

    #[test]
    fn constructors_pick_the_matching_code() {
        let span = Span::new(3, 7);
        assert_eq!(Diagnostic::lex("x", span).code, ErrorCode::Lex);
        assert_eq!(Diagnostic::parse("x", span).code, ErrorCode::Parse);
        assert_eq!(Diagnostic::type_error("x", span).code, ErrorCode::Type);
        assert_eq!(Diagnostic::manifest("x", span).code, ErrorCode::Manifest);
        assert_eq!(
            Diagnostic::type_error("x", span)
                .with_code(ErrorCode::UnknownName)
                .code,
            ErrorCode::UnknownName
        );
        assert_eq!(Diagnostic::type_error("boom", span).to_string(), "boom");
    }

    #[test]
    fn spans_join_and_measure() {
        let span = Span::new(4, 9);
        assert_eq!(span.len(), 5);
        assert_eq!(span.join(Span::new(0, 2)), Span::new(0, 9));
        assert_eq!(Span::new(9, 4).len(), 0);
        assert!(Span::new(9, 4).is_empty());
        assert!(!span.is_empty());
        assert_eq!(Span::empty(7), Span::new(7, 7));
        assert_eq!(Span::default(), Span::new(0, 0));
    }
}

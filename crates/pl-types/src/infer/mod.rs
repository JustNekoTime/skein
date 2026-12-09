//! Method modules split out of `lib.rs`; each holds part of `impl Checker`.

use super::*;

pub(crate) mod expr;
pub(crate) mod numeric;
pub(crate) mod pattern;
pub(crate) mod stmt;

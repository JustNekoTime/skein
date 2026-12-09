//! Instruction lowering helpers, one module per instruction family.

use super::*;

pub(crate) mod alloc;
pub(crate) mod bytes;
pub(crate) mod convert;
pub(crate) mod fs;
pub(crate) mod handles;
pub(crate) mod lists;
pub(crate) mod strings;
pub(crate) mod tasks;
pub(crate) mod tcp;

//! Instruction lowering helpers, one module per instruction family.

use super::*;

pub(crate) mod aggregates;
pub(crate) mod alloc;
pub(crate) mod arith;
pub(crate) mod bytes;
pub(crate) mod calls;
pub(crate) mod consts;
pub(crate) mod control;
pub(crate) mod convert;
pub(crate) mod elf;
pub(crate) mod fs;
pub(crate) mod handles;
pub(crate) mod lists;
pub(crate) mod os;
pub(crate) mod output;
pub(crate) mod strings;
pub(crate) mod tasks;
pub(crate) mod tcp;

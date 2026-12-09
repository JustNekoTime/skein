//! Cranelift backend and a minimal ELF linker for M4b.
//!
//! The output is a ready-to-run static ELF for x86-64 Linux. The code does not
//! use libc: `_start`, `write` and `exit` are implemented with syscall stubs.

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use cranelift_codegen::Context;
use cranelift_codegen::entity::EntityRef;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::types as cl;
use cranelift_codegen::ir::{
    AbiParam, Function as ClFunction, InstBuilder, MemFlags, Signature, TrapCode, UserFuncName,
    Value,
};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module, default_libcall_names};
use cranelift_object::{ObjectBuilder, ObjectModule};
use object::read::{Object as _, ObjectSection as _, ObjectSymbol as _};
use object::{RelocationKind, RelocationTarget, SectionIndex, SectionKind, SymbolIndex};
use pl_ir::{AdtLayout, BinaryOp, ElemType, Inst, RecordLayout, Type, UnaryOp};

mod dwarf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugFunction {
    pub name: String,
    pub file: String,
    pub line: u64,
    pub column: u64,
}

#[derive(Clone, Debug)]
pub struct CodegenError {
    message: String,
}

impl CodegenError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CodegenError {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    X86_64,
    Aarch64,
}

impl Target {
    /// The target that runs natively on this host.
    ///
    /// Tests and the CLI default to it, so the same code path produces a binary
    /// that can be executed (and compared against the interpreter) instead of one
    /// that needs an emulator.
    pub fn host() -> Self {
        if cfg!(target_arch = "aarch64") {
            Target::Aarch64
        } else {
            Target::X86_64
        }
    }

    fn isa_name(self) -> &'static str {
        match self {
            Target::X86_64 => "x86_64-unknown-linux-gnu",
            Target::Aarch64 => "aarch64-unknown-linux-gnu",
        }
    }

    fn machine(self) -> u16 {
        match self {
            Target::X86_64 => 62,
            Target::Aarch64 => 183,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Enable Cranelift opt_level=speed.
    pub optimize: bool,
    pub target: Target,
    /// Human-readable frame names for native backtraces.
    pub trace_names: HashMap<String, String>,
    /// Functions for which to generate DWARF line info.
    pub debug_functions: Vec<DebugFunction>,
}

/// Compile IR into a static x86-64 ELF.
pub fn compile(module: &pl_ir::Module) -> Result<Vec<u8>, CodegenError> {
    compile_with(module, Options::default())
}

pub fn compile_with(module: &pl_ir::Module, options: Options) -> Result<Vec<u8>, CodegenError> {
    let object = emit_object(module, &options)?;
    link_object(&object, options.target, &options.debug_functions)
}

fn cl_type(ty: Type) -> Option<cl::Type> {
    match ty {
        Type::Int
        | Type::Str
        | Type::Char
        | Type::Bytes
        | Type::List(_)
        | Type::NestedList(_)
        | Type::Record(_)
        | Type::Adt(_)
        | Type::Ref(_)
        | Type::Function(_) => Some(cl::I64),
        Type::Float => Some(cl::F64),
        Type::Bool => Some(cl::I8),
        Type::Unit => None,
    }
}

/// Unit functions still return i64 (0) so that `_start` can
/// uniformly take the return code from `rax`.
fn abi_ret(ty: Type) -> cl::Type {
    cl_type(ty).unwrap_or(cl::I64)
}

fn signature(params: &[Type], ret: Type) -> Signature {
    let mut signature = Signature::new(CallConv::SystemV);
    for param in params {
        let Some(ty) = cl_type(*param) else {
            continue;
        };
        signature.params.push(AbiParam::new(ty));
    }
    signature.returns.push(AbiParam::new(abi_ret(ret)));
    signature
}

struct CompiledModule {
    module: ObjectModule,
    func_ids: HashMap<String, FuncId>,
    print_id: FuncId,
    print_int_id: FuncId,
    println_str_id: FuncId,
    print_char_id: FuncId,
    print_float_id: FuncId,
    str_concat_id: FuncId,
    str_eq_id: FuncId,
    str_len_id: FuncId,
    int_to_str_id: FuncId,
    int_fmt_id: FuncId,
    bool_to_str_id: FuncId,
    char_to_str_id: FuncId,
    float_to_str_id: FuncId,
    bytes_get_id: FuncId,
    bytes_slice_id: FuncId,
    bytes_patch_id: FuncId,
    bytes_to_str_id: FuncId,
    bytes_display_id: FuncId,
    println_bytes_id: FuncId,
    read_file_id: FuncId,
    read_stdin_id: FuncId,
    write_file_id: FuncId,
    file_exists_id: FuncId,
    env_get_id: FuncId,
    raise_id: FuncId,
    sleep_id: FuncId,
    str_starts_id: FuncId,
    str_ends_id: FuncId,
    str_trim_id: FuncId,
    parse_int_id: FuncId,
    parse_float_id: FuncId,
    fmt_fixed_id: FuncId,
    read_u32_id: FuncId,
    read_u64_id: FuncId,
    write_u32_id: FuncId,
    write_u64_id: FuncId,
    elf_is_valid_id: FuncId,
    elf_section_id: FuncId,
    str_slice_id: FuncId,
    str_replace_id: FuncId,
    str_split_id: FuncId,
    str_split_whitespace_id: FuncId,
    spawn_begin_id: FuncId,
    task_return_id: FuncId,
    task_await_id: FuncId,
    task_self_id: FuncId,
    task_cancel_id: FuncId,
    task_release_id: FuncId,
    arena_alloc_id: FuncId,
    arena_clone_str_id: FuncId,
    arena_free_id: FuncId,
    heap_clone_str_id: FuncId,
    free_id: FuncId,
    list_reverse_id: FuncId,
    list_take_id: FuncId,
    list_drop_id: FuncId,
    list_push_id: FuncId,
    list_range_id: FuncId,
    list_sum_int_id: FuncId,
    list_sum_float_id: FuncId,
    str_cmp_id: FuncId,
    str_chars_id: FuncId,
    str_join_id: FuncId,
    str_find_id: FuncId,
    tcp_listen_id: FuncId,
    tcp_accept_id: FuncId,
    tcp_read_id: FuncId,
    tcp_read_line_id: FuncId,
    tcp_write_id: FuncId,
    tcp_local_addr_id: FuncId,
    tcp_close_id: FuncId,
    tcp_nonblocking_id: FuncId,
    tcp_accept_opt_id: FuncId,
    tcp_read_opt_id: FuncId,
    shared_new_id: FuncId,
    shared_get_id: FuncId,
    mutex_new_id: FuncId,
    mutex_get_id: FuncId,
    mutex_set_id: FuncId,
    mutex_lock_id: FuncId,
    mutex_unlock_id: FuncId,
    chan_new_id: FuncId,
    chan_send_id: FuncId,
    chan_recv_id: FuncId,
    handle_clone_id: FuncId,
    handle_unref_id: FuncId,
    shared_copy_str_id: FuncId,
    alloc_id: FuncId,
    list_get_id: FuncId,
    list_get_safe_id: FuncId,
    list_concat_id: FuncId,
    list_slice_id: FuncId,
    args_list_id: FuncId,
    panic_id: FuncId,
    exit_id: FuncId,
    trace_enter_id: FuncId,
    trace_leave_id: FuncId,
    trace_names: HashMap<String, String>,
    data_ids: HashMap<String, DataId>,
    bytes_data_ids: HashMap<Vec<u8>, DataId>,
    records: Vec<RecordLayout>,
    adts: Vec<AdtLayout>,
}

fn handle_ref_offset(kind: u8) -> i64 {
    match kind {
        0 => 8,
        1 | 2 => 16,
        3 => 544,
        _ => 0,
    }
}

fn emit_object(module: &pl_ir::Module, options: &Options) -> Result<Vec<u8>, CodegenError> {
    let mut flag_builder = settings::builder();
    flag_builder
        .set("is_pic", "false")
        .map_err(|error| CodegenError::new(format!("cranelift flags: {error}")))?;
    flag_builder
        .set("opt_level", if options.optimize { "speed" } else { "none" })
        .map_err(|error| CodegenError::new(format!("cranelift flags: {error}")))?;
    let isa_builder = cranelift_codegen::isa::lookup_by_name(options.target.isa_name())
        .map_err(|error| CodegenError::new(format!("target: {error}")))?;
    let isa = isa_builder
        .finish(settings::Flags::new(flag_builder))
        .map_err(|error| CodegenError::new(format!("cranelift isa: {error}")))?;
    let mut object_module = ObjectModule::new(
        ObjectBuilder::new(isa, "pl-native", default_libcall_names())
            .map_err(|error| CodegenError::new(format!("object module: {error}")))?,
    );

    let print_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.params.push(AbiParam::new(cl::I64));
        sig
    };
    let print_id = object_module
        .declare_function("pl_print", Linkage::Import, &print_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_print: {error}")))?;
    let print_int_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig
    };
    let print_int_id = object_module
        .declare_function("pl_println_int", Linkage::Import, &print_int_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_println_int: {error}")))?;
    let println_str_sig = print_int_sig.clone();
    let println_str_id = object_module
        .declare_function("pl_println_str", Linkage::Import, &println_str_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_println_str: {error}")))?;
    let print_char_id = object_module
        .declare_function("pl_println_char", Linkage::Import, &print_int_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_println_char: {error}")))?;
    let print_float_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::F64));
        sig
    };
    let print_float_id = object_module
        .declare_function("pl_println_float", Linkage::Import, &print_float_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_println_float: {error}")))?;
    let str_binary_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let str_concat_id = object_module
        .declare_function("pl_str_concat", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_concat: {error}")))?;
    let str_eq_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::I8));
        sig
    };
    let str_eq_id = object_module
        .declare_function("pl_str_eq", Linkage::Import, &str_eq_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_eq: {error}")))?;
    let str_len_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let str_len_id = object_module
        .declare_function("pl_str_len", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_len: {error}")))?;
    let int_to_str_id = object_module
        .declare_function("pl_int_to_str", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_int_to_str: {error}")))?;
    let int_fmt_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        for _ in 0..4 {
            sig.params.push(AbiParam::new(cl::I64));
        }
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let int_fmt_id = object_module
        .declare_function("pl_int_fmt", Linkage::Import, &int_fmt_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_int_fmt: {error}")))?;
    let bool_to_str_id = object_module
        .declare_function("pl_bool_to_str", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_bool_to_str: {error}")))?;
    let char_to_str_id = object_module
        .declare_function("pl_char_to_str", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_char_to_str: {error}")))?;
    let float_to_str_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::F64));
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let float_to_str_id = object_module
        .declare_function("pl_float_to_str", Linkage::Import, &float_to_str_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_float_to_str: {error}")))?;
    let bytes_two_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let bytes_three_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        for _ in 0..3 {
            sig.params.push(AbiParam::new(cl::I64));
        }
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let bytes_get_id = object_module
        .declare_function("pl_bytes_get", Linkage::Import, &bytes_two_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_bytes_get: {error}")))?;
    let bytes_slice_id = object_module
        .declare_function("pl_bytes_slice", Linkage::Import, &bytes_three_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_bytes_slice: {error}")))?;
    let bytes_patch_id = object_module
        .declare_function("pl_bytes_patch", Linkage::Import, &bytes_three_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_bytes_patch: {error}")))?;
    let bytes_to_str_id = object_module
        .declare_function("pl_bytes_to_str", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_bytes_to_str: {error}")))?;
    let bytes_display_id = object_module
        .declare_function("pl_bytes_display", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_bytes_display: {error}")))?;
    let println_bytes_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig
    };
    let println_bytes_id = object_module
        .declare_function("pl_println_bytes", Linkage::Import, &println_bytes_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_println_bytes: {error}")))?;
    let read_file_id = object_module
        .declare_function("pl_read_file", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_read_file: {error}")))?;
    let read_stdin_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let read_stdin_id = object_module
        .declare_function("pl_read_stdin", Linkage::Import, &read_stdin_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_read_stdin: {error}")))?;
    let write_file_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.params.push(AbiParam::new(cl::I64));
        sig
    };
    let write_file_id = object_module
        .declare_function("pl_write_file", Linkage::Import, &write_file_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_write_file: {error}")))?;
    let file_exists_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::I8));
        sig
    };
    let file_exists_id = object_module
        .declare_function("pl_file_exists", Linkage::Import, &file_exists_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_file_exists: {error}")))?;
    let env_get_id = object_module
        .declare_function("pl_env_get", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_env_get: {error}")))?;
    let raise_id = object_module
        .declare_function("pl_raise", Linkage::Import, &println_str_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_raise: {error}")))?;
    let sleep_id = object_module
        .declare_function("pl_sleep", Linkage::Import, &println_str_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_sleep: {error}")))?;
    let str_bool_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::I8));
        sig
    };
    let str_starts_id = object_module
        .declare_function("pl_str_starts", Linkage::Import, &str_bool_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_starts: {error}")))?;
    let str_ends_id = object_module
        .declare_function("pl_str_ends", Linkage::Import, &str_bool_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_ends: {error}")))?;
    let str_trim_id = object_module
        .declare_function("pl_str_trim", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_trim: {error}")))?;
    let parse_int_id = object_module
        .declare_function("pl_parse_int", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_parse_int: {error}")))?;
    let parse_float_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::F64));
        sig
    };
    let parse_float_id = object_module
        .declare_function("pl_parse_float", Linkage::Import, &parse_float_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_parse_float: {error}")))?;
    let fmt_fixed_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::F64));
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let fmt_fixed_id = object_module
        .declare_function("pl_fmt_fixed", Linkage::Import, &fmt_fixed_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_fmt_fixed: {error}")))?;
    let read_u32_id = object_module
        .declare_function("pl_read_u32", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_read_u32: {error}")))?;
    let read_u64_id = object_module
        .declare_function("pl_read_u64", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_read_u64: {error}")))?;
    let write_u32_id = object_module
        .declare_function("pl_write_u32", Linkage::Import, &bytes_three_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_write_u32: {error}")))?;
    let write_u64_id = object_module
        .declare_function("pl_write_u64", Linkage::Import, &bytes_three_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_write_u64: {error}")))?;
    let elf_is_valid_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::I8));
        sig
    };
    let elf_is_valid_id = object_module
        .declare_function("pl_elf_is_valid", Linkage::Import, &elf_is_valid_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_elf_is_valid: {error}")))?;
    let elf_section_id = object_module
        .declare_function("pl_elf_section", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_elf_section: {error}")))?;
    let str_slice_id = object_module
        .declare_function("pl_str_slice", Linkage::Import, &bytes_three_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_slice: {error}")))?;
    let str_replace_id = object_module
        .declare_function("pl_str_replace", Linkage::Import, &bytes_three_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_replace: {error}")))?;
    let str_split_id = object_module
        .declare_function("pl_str_split", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_split: {error}")))?;
    let str_split_whitespace_id = object_module
        .declare_function("pl_str_split_whitespace", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_split_whitespace: {error}")))?;
    let spawn_begin_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let spawn_begin_id = object_module
        .declare_function("pl_spawn_begin", Linkage::Import, &spawn_begin_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_spawn_begin: {error}")))?;
    let task_return_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        for _ in 0..3 {
            sig.params.push(AbiParam::new(cl::I64));
        }
        sig
    };
    let task_return_id = object_module
        .declare_function("pl_task_return", Linkage::Import, &task_return_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_task_return: {error}")))?;
    let task_await_id = object_module
        .declare_function("pl_task_await", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_task_await: {error}")))?;
    let task_self_id = object_module
        .declare_function("pl_task_self", Linkage::Import, &println_str_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_task_self: {error}")))?;
    let task_cancel_id = object_module
        .declare_function("pl_task_cancel", Linkage::Import, &println_str_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_task_cancel: {error}")))?;
    let task_release_id = object_module
        .declare_function("pl_task_release", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_task_release: {error}")))?;
    let arena_alloc_id = object_module
        .declare_function("pl_arena_alloc", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_arena_alloc: {error}")))?;
    let arena_clone_str_id = object_module
        .declare_function("pl_arena_clone_str", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_arena_clone_str: {error}")))?;
    let arena_free_id = object_module
        .declare_function("pl_arena_free", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_arena_free: {error}")))?;
    let heap_clone_str_id = object_module
        .declare_function("pl_heap_clone_str", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_heap_clone_str: {error}")))?;
    let free_id = object_module
        .declare_function("pl_free", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_free: {error}")))?;
    let list_reverse_id = object_module
        .declare_function("pl_list_reverse", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_reverse: {error}")))?;
    let list_take_id = object_module
        .declare_function("pl_list_take", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_take: {error}")))?;
    let list_drop_id = object_module
        .declare_function("pl_list_drop", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_drop: {error}")))?;
    let list_push_id = object_module
        .declare_function("pl_list_push", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_push: {error}")))?;
    let list_range_id = object_module
        .declare_function("pl_list_range", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_range: {error}")))?;
    let list_sum_int_id = object_module
        .declare_function("pl_list_sum_int", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_sum_int: {error}")))?;
    let list_sum_float_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig.returns.push(AbiParam::new(cl::F64));
        sig
    };
    let list_sum_float_id = object_module
        .declare_function("pl_list_sum_float", Linkage::Import, &list_sum_float_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_sum_float: {error}")))?;
    let str_cmp_id = object_module
        .declare_function("pl_str_cmp", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_cmp: {error}")))?;
    let str_chars_id = object_module
        .declare_function("pl_str_chars", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_chars: {error}")))?;
    let str_join_id = object_module
        .declare_function("pl_str_join", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_join: {error}")))?;
    let str_find_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        for _ in 0..3 {
            sig.params.push(AbiParam::new(cl::I64));
        }
        sig.returns.push(AbiParam::new(cl::I64));
        sig
    };
    let str_find_id = object_module
        .declare_function("pl_str_find", Linkage::Import, &str_find_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_str_find: {error}")))?;
    let tcp_listen_id = object_module
        .declare_function("pl_tcp_listen", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_listen: {error}")))?;
    let tcp_accept_id = object_module
        .declare_function("pl_tcp_accept", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_accept: {error}")))?;
    let tcp_read_id = object_module
        .declare_function("pl_tcp_read", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_read: {error}")))?;
    let tcp_read_line_id = object_module
        .declare_function("pl_tcp_read_line", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_read_line: {error}")))?;
    let tcp_write_id = object_module
        .declare_function("pl_tcp_write", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_write: {error}")))?;
    let tcp_local_addr_id = object_module
        .declare_function("pl_tcp_local_addr", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_local_addr: {error}")))?;
    let tcp_close_id = object_module
        .declare_function("pl_tcp_close", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_close: {error}")))?;
    let tcp_nonblocking_id = object_module
        .declare_function("pl_tcp_nonblocking", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_nonblocking: {error}")))?;
    let tcp_accept_opt_id = object_module
        .declare_function("pl_tcp_accept_opt", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_accept_opt: {error}")))?;
    let tcp_read_opt_id = object_module
        .declare_function("pl_tcp_read_opt", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_tcp_read_opt: {error}")))?;
    let shared_new_id = object_module
        .declare_function("pl_shared_new", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_shared_new: {error}")))?;
    let shared_get_id = object_module
        .declare_function("pl_shared_get", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_shared_get: {error}")))?;
    let mutex_new_id = object_module
        .declare_function("pl_mutex_new", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_mutex_new: {error}")))?;
    let mutex_get_id = object_module
        .declare_function("pl_mutex_get", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_mutex_get: {error}")))?;
    let mutex_set_id = object_module
        .declare_function("pl_mutex_set", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_mutex_set: {error}")))?;
    let mutex_lock_id = object_module
        .declare_function("pl_mutex_lock", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_mutex_lock: {error}")))?;
    let mutex_unlock_id = object_module
        .declare_function("pl_mutex_unlock", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_mutex_unlock: {error}")))?;
    let chan_new_id = object_module
        .declare_function("pl_chan_new", Linkage::Import, &spawn_begin_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_chan_new: {error}")))?;
    let chan_send_id = object_module
        .declare_function("pl_chan_send", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_chan_send: {error}")))?;
    let chan_recv_id = object_module
        .declare_function("pl_chan_recv", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_chan_recv: {error}")))?;
    let handle_clone_id = object_module
        .declare_function("pl_handle_clone", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_handle_clone: {error}")))?;
    let handle_unref_id = object_module
        .declare_function("pl_handle_unref", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_handle_unref: {error}")))?;
    let shared_copy_str_id = object_module
        .declare_function("pl_shared_copy_str", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_shared_copy_str: {error}")))?;
    let alloc_id = object_module
        .declare_function("pl_alloc", Linkage::Import, &str_len_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_alloc: {error}")))?;
    let list_get_id = object_module
        .declare_function("pl_list_get", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_get: {error}")))?;
    let list_get_safe_id = object_module
        .declare_function("pl_list_get_safe", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_get_safe: {error}")))?;
    let list_concat_id = object_module
        .declare_function("pl_list_concat", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_concat: {error}")))?;
    let list_slice_id = object_module
        .declare_function("pl_list_slice", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_list_slice: {error}")))?;
    let args_list_id = object_module
        .declare_function("pl_args_list", Linkage::Import, &str_binary_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_args_list: {error}")))?;
    let panic_sig = {
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(cl::I64));
        sig
    };
    let panic_id = object_module
        .declare_function("pl_panic", Linkage::Import, &panic_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_panic: {error}")))?;
    let exit_id = object_module
        .declare_function("pl_exit", Linkage::Import, &panic_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_exit: {error}")))?;
    let trace_enter_id = object_module
        .declare_function("pl_trace_enter", Linkage::Import, &panic_sig)
        .map_err(|error| CodegenError::new(format!("declare pl_trace_enter: {error}")))?;
    let trace_leave_id = object_module
        .declare_function(
            "pl_trace_leave",
            Linkage::Import,
            &Signature::new(CallConv::SystemV),
        )
        .map_err(|error| CodegenError::new(format!("declare pl_trace_leave: {error}")))?;

    let mut func_ids = HashMap::new();
    for function in &module.functions {
        let params: Vec<Type> = function
            .params
            .iter()
            .filter_map(|reg| function.reg_type(*reg))
            .collect();
        let sig = signature(&params, function.ret);
        let linkage = if function.name == "main" {
            Linkage::Export
        } else {
            Linkage::Local
        };
        let id = object_module
            .declare_function(&function.name, linkage, &sig)
            .map_err(|error| {
                CodegenError::new(format!(
                    "failed to declare function `{}`: {error}",
                    function.name
                ))
            })?;
        func_ids.insert(function.name.clone(), id);
    }

    let mut strings = BTreeSet::new();
    let mut bytes_literals = BTreeSet::new();
    strings.insert("division by zero or overflow".to_string());
    strings.insert("integer overflow".to_string());
    strings.insert("shift out of range".to_string());
    strings.insert("os_raise refuses an uncatchable signal".to_string());
    strings.insert("range limit exceeded".to_string());
    strings.insert("read_file limit exceeded".to_string());
    strings.insert("read_stdin_bytes limit exceeded".to_string());
    strings.insert("tcp_read_line limit exceeded".to_string());
    let mut trace_names = HashMap::new();
    for function in &module.functions {
        let display = options
            .trace_names
            .get(&function.name)
            .cloned()
            .unwrap_or_else(|| function.name.clone());
        trace_names.insert(function.name.clone(), display.clone());
        strings.insert(display);
        for inst in &function.body {
            match inst {
                Inst::PrintStr(text) | Inst::ConstStr { value: text, .. } => {
                    strings.insert(text.clone());
                }
                Inst::ConstBytes { value, .. } => {
                    bytes_literals.insert(value.clone());
                }
                _ => {}
            }
        }
    }
    let mut data_ids = HashMap::new();
    for (index, text) in strings.into_iter().enumerate() {
        let name = format!("pl_str_{index}");
        let id = object_module
            .declare_data(&name, Linkage::Local, false, false)
            .map_err(|error| CodegenError::new(format!("declare {name}: {error}")))?;
        let mut bytes = (text.len() as u64).to_le_bytes().to_vec();
        bytes.extend_from_slice(text.as_bytes());
        let mut data = DataDescription::new();
        data.define(bytes.into_boxed_slice());
        data.set_align(8);
        object_module
            .define_data(id, &data)
            .map_err(|error| CodegenError::new(format!("define {name}: {error}")))?;
        data_ids.insert(text, id);
    }
    let mut bytes_data_ids = HashMap::new();
    for (index, value) in bytes_literals.into_iter().enumerate() {
        let name = format!("pl_bytes_{index}");
        let id = object_module
            .declare_data(&name, Linkage::Local, false, false)
            .map_err(|error| CodegenError::new(format!("declare {name}: {error}")))?;
        let mut bytes = (value.len() as u64).to_le_bytes().to_vec();
        bytes.extend_from_slice(&value);
        let mut data = DataDescription::new();
        data.define(bytes.into_boxed_slice());
        data.set_align(8);
        object_module
            .define_data(id, &data)
            .map_err(|error| CodegenError::new(format!("define {name}: {error}")))?;
        bytes_data_ids.insert(value, id);
    }

    let mut compiled = CompiledModule {
        module: object_module,
        func_ids,
        print_id,
        print_int_id,
        println_str_id,
        print_char_id,
        print_float_id,
        str_concat_id,
        str_eq_id,
        str_len_id,
        int_to_str_id,
        int_fmt_id,
        bool_to_str_id,
        char_to_str_id,
        float_to_str_id,
        bytes_get_id,
        bytes_slice_id,
        bytes_patch_id,
        bytes_to_str_id,
        bytes_display_id,
        println_bytes_id,
        read_file_id,
        read_stdin_id,
        write_file_id,
        file_exists_id,
        env_get_id,
        raise_id,
        sleep_id,
        str_starts_id,
        str_ends_id,
        str_trim_id,
        parse_int_id,
        parse_float_id,
        fmt_fixed_id,
        read_u32_id,
        read_u64_id,
        write_u32_id,
        write_u64_id,
        elf_is_valid_id,
        elf_section_id,
        str_slice_id,
        str_replace_id,
        str_split_id,
        str_split_whitespace_id,
        spawn_begin_id,
        task_return_id,
        task_await_id,
        task_self_id,
        task_cancel_id,
        task_release_id,
        arena_alloc_id,
        arena_clone_str_id,
        arena_free_id,
        heap_clone_str_id,
        free_id,
        list_reverse_id,
        list_take_id,
        list_drop_id,
        list_push_id,
        list_range_id,
        list_sum_int_id,
        list_sum_float_id,
        str_cmp_id,
        str_chars_id,
        str_join_id,
        str_find_id,
        tcp_listen_id,
        tcp_accept_id,
        tcp_read_id,
        tcp_read_line_id,
        tcp_write_id,
        tcp_local_addr_id,
        tcp_close_id,
        tcp_nonblocking_id,
        tcp_accept_opt_id,
        tcp_read_opt_id,
        shared_new_id,
        shared_get_id,
        mutex_new_id,
        mutex_get_id,
        mutex_set_id,
        mutex_lock_id,
        mutex_unlock_id,
        chan_new_id,
        chan_send_id,
        chan_recv_id,
        handle_clone_id,
        handle_unref_id,
        shared_copy_str_id,
        alloc_id,
        list_get_id,
        list_get_safe_id,
        list_concat_id,
        list_slice_id,
        args_list_id,
        panic_id,
        exit_id,
        trace_enter_id,
        trace_leave_id,
        trace_names,
        data_ids,
        bytes_data_ids,
        records: module.records.clone(),
        adts: module.adts.clone(),
    };

    for function in &module.functions {
        compile_function(&mut compiled, function)?;
    }
    emit_entry_wrapper(&mut compiled, module)?;

    let product = compiled.module.finish();
    product
        .emit()
        .map_err(|error| CodegenError::new(format!("object emit: {error}")))
}

fn emit_entry_wrapper(
    compiled: &mut CompiledModule,
    module: &pl_ir::Module,
) -> Result<(), CodegenError> {
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .ok_or_else(|| CodegenError::new("no `main` in IR"))?;
    let main_id = *compiled
        .func_ids
        .get("main")
        .ok_or_else(|| CodegenError::new("`main` is not declared"))?;

    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.push(AbiParam::new(cl::I64));
    sig.params.push(AbiParam::new(cl::I64));
    sig.returns.push(AbiParam::new(cl::I64));
    let func_id = compiled
        .module
        .declare_function("__pl_entry", Linkage::Export, &sig)
        .map_err(|error| CodegenError::new(format!("declare __pl_entry: {error}")))?;

    let mut ctx = Context::new();
    ctx.func = ClFunction::with_name_signature(UserFuncName::user(0, func_id.as_u32()), sig);
    let mut builder_ctx = FunctionBuilderContext::new();
    {
        let mut builder = FunctionBuilder::new(&mut ctx.func, &mut builder_ctx);
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        builder.switch_to_block(entry);
        let params = builder.block_params(entry).to_vec();

        let args = if main.params.is_empty() {
            Vec::new()
        } else if main.params.len() == 1 {
            let args_list = compiled
                .module
                .declare_func_in_func(compiled.args_list_id, builder.func);
            let call = builder.ins().call(args_list, &[params[0], params[1]]);
            vec![builder.inst_results(call)[0]]
        } else {
            return Err(CodegenError::new("`main` must take 0 or 1 argument"));
        };

        let main_ref = compiled.module.declare_func_in_func(main_id, builder.func);
        let call = builder.ins().call(main_ref, &args);
        let mut value = builder
            .inst_results(call)
            .first()
            .copied()
            .unwrap_or_else(|| builder.ins().iconst(cl::I64, 0));
        if main.ret == Type::Bool {
            value = builder.ins().uextend(cl::I64, value);
        }
        builder.ins().return_(&[value]);
        builder.seal_all_blocks();
    }
    compiled
        .module
        .define_function(func_id, &mut ctx)
        .map_err(|error| CodegenError::new(format!("define __pl_entry: {error}")))?;
    Ok(())
}

/// Emit `if condition { pl_panic(message) }` and continue in a fresh block.
///
/// This is how a runtime guard keeps the native backend in step with the
/// interpreter: the same program has to report an error instead of reaching a
/// stub that would corrupt state, kill the process or allocate without bound.
fn emit_guard(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    condition: Value,
    message: &str,
) -> Result<(), CodegenError> {
    let panic = builder.create_block();
    let ok = builder.create_block();
    builder.ins().brif(condition, panic, &[], ok, &[]);
    builder.switch_to_block(panic);
    let data_id = *compiled
        .data_ids
        .get(message)
        .ok_or_else(|| CodegenError::new(format!("no string for {message}")))?;
    let global = compiled.module.declare_data_in_func(data_id, builder.func);
    let message_value = builder.ins().global_value(cl::I64, global);
    let panic_fn = compiled
        .module
        .declare_func_in_func(compiled.panic_id, builder.func);
    builder.ins().call(panic_fn, &[message_value]);
    builder.ins().trap(PANIC_TRAP);
    builder.switch_to_block(ok);
    Ok(())
}

/// Emit a guard that the value of a Str/Bytes register is at most `limit` bytes.
fn emit_len_guard(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    value: Value,
    limit: i64,
    message: &str,
) -> Result<(), CodegenError> {
    let len_fn = compiled
        .module
        .declare_func_in_func(compiled.str_len_id, builder.func);
    let call = builder.ins().call(len_fn, &[value]);
    let len = builder.inst_results(call)[0];
    let limit = builder.ins().iconst(cl::I64, limit);
    let too_big = builder.ins().icmp(IntCC::SignedGreaterThan, len, limit);
    emit_guard(builder, compiled, too_big, message)
}

fn compile_function(
    compiled: &mut CompiledModule,
    function: &pl_ir::Function,
) -> Result<(), CodegenError> {
    let func_id = *compiled.func_ids.get(&function.name).ok_or_else(|| {
        CodegenError::new(format!("function `{}` is not declared", function.name))
    })?;
    let params: Vec<Type> = function
        .params
        .iter()
        .filter_map(|reg| function.reg_type(*reg))
        .collect();
    let sig = signature(&params, function.ret);

    let mut ctx = Context::new();
    ctx.func = ClFunction::with_name_signature(UserFuncName::user(0, func_id.as_u32()), sig);
    let mut builder_ctx = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut ctx.func, &mut builder_ctx);

    let mut variables = Vec::new();
    for (index, ty) in function.regs.iter().enumerate() {
        let Some(ty) = cl_type(*ty) else {
            return Err(CodegenError::new(format!(
                "Unit register in `{}` is not supported",
                function.name
            )));
        };
        let variable = Variable::new(index);
        builder.declare_var(variable, ty);
        variables.push(variable);
    }

    let labels: BTreeSet<u32> = function
        .body
        .iter()
        .filter_map(|inst| match inst {
            Inst::Label(label) => Some(label.0),
            _ => None,
        })
        .collect();
    let mut blocks = HashMap::new();
    for label in &labels {
        blocks.insert(*label, builder.create_block());
    }

    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let mut filled = false;
    let entry_params = builder.block_params(entry).to_vec();
    for (reg, value) in function.params.iter().zip(entry_params) {
        builder.def_var(variables[reg.0 as usize], value);
    }

    let trace_display = compiled
        .trace_names
        .get(&function.name)
        .ok_or_else(|| CodegenError::new("function name is not declared"))?;
    let trace_name = *compiled
        .data_ids
        .get(trace_display)
        .ok_or_else(|| CodegenError::new("function name is not declared"))?;
    let trace_global = compiled
        .module
        .declare_data_in_func(trace_name, builder.func);
    let trace_ptr = builder.ins().global_value(cl::I64, trace_global);
    let trace_enter = compiled
        .module
        .declare_func_in_func(compiled.trace_enter_id, builder.func);
    builder.ins().call(trace_enter, &[trace_ptr]);

    for inst in &function.body {
        if let Inst::Label(label) = inst {
            let block = *blocks
                .get(&label.0)
                .ok_or_else(|| CodegenError::new("label has no block"))?;
            if filled {
                builder.switch_to_block(block);
            } else {
                builder.ins().jump(block, &[]);
                builder.switch_to_block(block);
            }
            filled = false;
            continue;
        }

        if filled {
            // Code after a terminator is unreachable. Give it a separate block
            // so Cranelift does not complain about instructions after return/jump.
            let dead = builder.create_block();
            builder.switch_to_block(dead);
            filled = false;
        }
        match inst {
            Inst::ConstInt { dst, value } => {
                let value = builder.ins().iconst(cl::I64, *value);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ConstBool { dst, value } => {
                let value = builder.ins().iconst(cl::I8, i64::from(*value));
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ConstFloat { dst, value } => {
                let value = builder.ins().f64const(*value);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ConstStr { dst, value } => {
                let data_id = *compiled
                    .data_ids
                    .get(value)
                    .ok_or_else(|| CodegenError::new("string is not declared"))?;
                let global = compiled.module.declare_data_in_func(data_id, builder.func);
                let ptr = builder.ins().global_value(cl::I64, global);
                builder.def_var(variables[dst.0 as usize], ptr);
            }
            Inst::ConstBytes { dst, value } => {
                let data_id = *compiled
                    .bytes_data_ids
                    .get(value)
                    .ok_or_else(|| CodegenError::new("byte literal is not declared"))?;
                let global = compiled.module.declare_data_in_func(data_id, builder.func);
                let ptr = builder.ins().global_value(cl::I64, global);
                builder.def_var(variables[dst.0 as usize], ptr);
            }
            Inst::Copy { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::Binary { dst, op, lhs, rhs } => {
                let left = builder.use_var(variables[lhs.0 as usize]);
                let right = builder.use_var(variables[rhs.0 as usize]);
                let ty = function
                    .reg_type(*dst)
                    .ok_or_else(|| CodegenError::new("register type is unknown"))?;
                let operand_ty = function.reg_type(*lhs).unwrap_or(ty);
                if ty == Type::Int
                    && matches!(
                        op,
                        BinaryOp::Add
                            | BinaryOp::Sub
                            | BinaryOp::Mul
                            | BinaryOp::Div
                            | BinaryOp::Mod
                            | BinaryOp::Shl
                            | BinaryOp::Shr
                    )
                {
                    let ok = builder.create_block();
                    let panic = builder.create_block();
                    let end = builder.create_block();
                    let (condition, precomputed, message, trap) = match op {
                        BinaryOp::Add => {
                            let (value, overflow) = builder.ins().sadd_overflow(left, right);
                            (
                                overflow,
                                Some(value),
                                "integer overflow",
                                TrapCode::INTEGER_OVERFLOW,
                            )
                        }
                        BinaryOp::Sub => {
                            let (value, overflow) = builder.ins().ssub_overflow(left, right);
                            (
                                overflow,
                                Some(value),
                                "integer overflow",
                                TrapCode::INTEGER_OVERFLOW,
                            )
                        }
                        BinaryOp::Mul => {
                            let (value, overflow) = builder.ins().smul_overflow(left, right);
                            (
                                overflow,
                                Some(value),
                                "integer overflow",
                                TrapCode::INTEGER_OVERFLOW,
                            )
                        }
                        BinaryOp::Div | BinaryOp::Mod => {
                            let zero = builder.ins().iconst(cl::I64, 0);
                            let min = builder.ins().iconst(cl::I64, i64::MIN);
                            let neg_one = builder.ins().iconst(cl::I64, -1);
                            let is_zero = builder.ins().icmp(IntCC::Equal, right, zero);
                            let is_min = builder.ins().icmp(IntCC::Equal, left, min);
                            let is_neg_one = builder.ins().icmp(IntCC::Equal, right, neg_one);
                            let is_overflow = builder.ins().band(is_min, is_neg_one);
                            let bad = builder.ins().bor(is_zero, is_overflow);
                            (
                                bad,
                                None,
                                "division by zero or overflow",
                                TrapCode::INTEGER_DIVISION_BY_ZERO,
                            )
                        }
                        BinaryOp::Shl | BinaryOp::Shr => {
                            let limit = builder.ins().iconst(cl::I64, 64);
                            let out_of_range =
                                builder
                                    .ins()
                                    .icmp(IntCC::UnsignedGreaterThanOrEqual, right, limit);
                            (
                                out_of_range,
                                None,
                                "shift out of range",
                                TrapCode::INTEGER_OVERFLOW,
                            )
                        }
                        _ => unreachable!(),
                    };
                    builder.ins().brif(condition, panic, &[], ok, &[]);
                    builder.switch_to_block(panic);
                    let data_id = *compiled
                        .data_ids
                        .get(message)
                        .ok_or_else(|| CodegenError::new(format!("no string for {message}")))?;
                    let global = compiled.module.declare_data_in_func(data_id, builder.func);
                    let message_value = builder.ins().global_value(cl::I64, global);
                    let panic_fn = compiled
                        .module
                        .declare_func_in_func(compiled.panic_id, builder.func);
                    builder.ins().call(panic_fn, &[message_value]);
                    builder.ins().trap(trap);
                    builder.switch_to_block(ok);
                    let value = match precomputed {
                        Some(value) => value,
                        None => emit_binary(&mut builder, *op, operand_ty, left, right),
                    };
                    builder.def_var(variables[dst.0 as usize], value);
                    builder.ins().jump(end, &[]);
                    builder.switch_to_block(end);
                } else {
                    let value = emit_binary(&mut builder, *op, operand_ty, left, right);
                    builder.def_var(variables[dst.0 as usize], value);
                }
            }
            Inst::Unary { dst, op, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let value = match op {
                    UnaryOp::Neg => {
                        if function
                            .reg_type(pl_ir::Reg(dst.0))
                            .is_some_and(|ty| ty == Type::Float)
                        {
                            builder.ins().fneg(value)
                        } else {
                            builder.ins().ineg(value)
                        }
                    }
                    UnaryOp::Not => {
                        let one = builder.ins().iconst(cl::I8, 1);
                        builder.ins().bxor(value, one)
                    }
                };
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrConcat { dst, lhs, rhs } => {
                let lhs = builder.use_var(variables[lhs.0 as usize]);
                let rhs = builder.use_var(variables[rhs.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_concat_id, builder.func);
                let call = builder.ins().call(callee, &[lhs, rhs]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrEq { dst, lhs, rhs } => {
                let lhs = builder.use_var(variables[lhs.0 as usize]);
                let rhs = builder.use_var(variables[rhs.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_eq_id, builder.func);
                let call = builder.ins().call(callee, &[lhs, rhs]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrLen { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_len_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::IntToStr { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.int_to_str_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::IntToStrFmt {
                dst,
                src,
                base,
                width,
                uppercase,
            } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let base = builder.ins().iconst(cl::I64, i64::from(*base));
                let width = builder.ins().iconst(cl::I64, i64::from(*width));
                let uppercase = builder.ins().iconst(cl::I64, i64::from(*uppercase));
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.int_fmt_id, builder.func);
                let call = builder.ins().call(callee, &[value, base, width, uppercase]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BytesLen { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_len_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BytesGet { dst, src, index } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let index = builder.use_var(variables[index.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.bytes_get_id, builder.func);
                let call = builder.ins().call(callee, &[value, index]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BytesSlice {
                dst,
                src,
                start,
                end,
            } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let start = builder.use_var(variables[start.0 as usize]);
                let end = builder.use_var(variables[end.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.bytes_slice_id, builder.func);
                let call = builder.ins().call(callee, &[value, start, end]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BytesConcat { dst, lhs, rhs } => {
                let lhs = builder.use_var(variables[lhs.0 as usize]);
                let rhs = builder.use_var(variables[rhs.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_concat_id, builder.func);
                let call = builder.ins().call(callee, &[lhs, rhs]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BytesPatch {
                dst,
                src,
                offset,
                replacement,
            } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let offset = builder.use_var(variables[offset.0 as usize]);
                let replacement = builder.use_var(variables[replacement.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.bytes_patch_id, builder.func);
                let call = builder.ins().call(callee, &[value, offset, replacement]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BytesEq { dst, lhs, rhs } => {
                let lhs = builder.use_var(variables[lhs.0 as usize]);
                let rhs = builder.use_var(variables[rhs.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_eq_id, builder.func);
                let call = builder.ins().call(callee, &[lhs, rhs]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrBytes { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BytesToStr { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.bytes_to_str_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ReadFile { dst, path } => {
                let path = builder.use_var(variables[path.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.read_file_id, builder.func);
                let call = builder.ins().call(callee, &[path]);
                let value = builder.inst_results(call)[0];
                // Same ceiling as the interpreter. The stub has already read the
                // file, so this turns a silent success into the error the
                // interpreter reports; bounding the read itself would need the
                // check inside the hand-written stub (`runtime/stubs.s`), whose
                // offsets come from `gen_offsets.py`.
                emit_len_guard(
                    &mut builder,
                    compiled,
                    value,
                    MAX_FILE_BYTES,
                    "read_file limit exceeded",
                )?;
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::WriteFile { path, content } => {
                let path = builder.use_var(variables[path.0 as usize]);
                let content = builder.use_var(variables[content.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.write_file_id, builder.func);
                builder.ins().call(callee, &[path, content]);
            }
            Inst::SpawnBegin { dst } => {
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.spawn_begin_id, builder.func);
                let call = builder.ins().call(callee, &[]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TaskPid { dst, task } => {
                let task = builder.use_var(variables[task.0 as usize]);
                let value = builder.ins().load(cl::I64, MemFlags::new(), task, 0);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TaskSelf { task } => {
                let task = builder.use_var(variables[task.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.task_self_id, builder.func);
                builder.ins().call(callee, &[task]);
            }
            Inst::TaskReturn { task, value, ty } => {
                let task = builder.use_var(variables[task.0 as usize]);
                let raw = match value {
                    Some(reg) => {
                        let value = builder.use_var(variables[reg.0 as usize]);
                        match ty {
                            Type::Bool => builder.ins().uextend(cl::I64, value),
                            Type::Float => builder.ins().bitcast(cl::I64, MemFlags::new(), value),
                            _ => value,
                        }
                    }
                    None => builder.ins().iconst(cl::I64, 0),
                };
                let kind = match ty {
                    Type::Unit => 0,
                    Type::Int | Type::Bool | Type::Char | Type::Ref(_) | Type::Function(_) => 1,
                    Type::Float => 2,
                    Type::Str
                    | Type::Bytes
                    | Type::List(_)
                    | Type::NestedList(_)
                    | Type::Record(_)
                    | Type::Adt(_) => 3,
                };
                let kind = builder.ins().iconst(cl::I64, kind);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.task_return_id, builder.func);
                builder.ins().call(callee, &[task, raw, kind]);
            }
            Inst::Await { dst, task, ty } => {
                let task = builder.use_var(variables[task.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.task_await_id, builder.func);
                let call = builder.ins().call(callee, &[task]);
                if let Some(dst) = dst {
                    let value = builder.inst_results(call)[0];
                    let value = match ty {
                        Type::Float => builder.ins().bitcast(cl::F64, MemFlags::new(), value),
                        Type::Bool => builder.ins().ireduce(cl::I8, value),
                        _ => value,
                    };
                    builder.def_var(variables[dst.0 as usize], value);
                }
            }
            Inst::TaskCancel { task } => {
                let task = builder.use_var(variables[task.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.task_cancel_id, builder.func);
                builder.ins().call(callee, &[task]);
            }
            Inst::TaskRelease { task } => {
                let task = builder.use_var(variables[task.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.task_release_id, builder.func);
                builder.ins().call(callee, &[task]);
            }
            Inst::AllocShared { dst, size } => {
                let size = builder.use_var(variables[size.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.arena_alloc_id, builder.func);
                let call = builder.ins().call(callee, &[size]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ArenaStrClone { dst, src } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.arena_clone_str_id, builder.func);
                let call = builder.ins().call(callee, &[src]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::Free { ptr, size } => {
                let ptr = builder.use_var(variables[ptr.0 as usize]);
                let size = builder.use_var(variables[size.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.free_id, builder.func);
                builder.ins().call(callee, &[ptr, size]);
            }
            Inst::ArenaFree { ptr, size } => {
                let ptr = builder.use_var(variables[ptr.0 as usize]);
                let size = builder.use_var(variables[size.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.arena_free_id, builder.func);
                builder.ins().call(callee, &[ptr, size]);
            }
            Inst::AllocHeap { dst, size } => {
                let size = builder.use_var(variables[size.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.alloc_id, builder.func);
                let call = builder.ins().call(callee, &[size]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::HeapStrClone { dst, src } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.heap_clone_str_id, builder.func);
                let call = builder.ins().call(callee, &[src]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListReverse { dst, src } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.list_reverse_id, builder.func);
                let call = builder.ins().call(callee, &[src]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListTake { dst, src, count } | Inst::ListDrop { dst, src, count } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let count = builder.use_var(variables[count.0 as usize]);
                let id = if matches!(inst, Inst::ListTake { .. }) {
                    compiled.list_take_id
                } else {
                    compiled.list_drop_id
                };
                let callee = compiled.module.declare_func_in_func(id, builder.func);
                let call = builder.ins().call(callee, &[src, count]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListPush {
                dst,
                list,
                value,
                elem,
            } => {
                let list = builder.use_var(variables[list.0 as usize]);
                let mut value = builder.use_var(variables[value.0 as usize]);
                if *elem == ElemType::Bool {
                    value = builder.ins().uextend(cl::I64, value);
                } else if *elem == ElemType::Float {
                    value = builder.ins().bitcast(cl::I64, MemFlags::new(), value);
                }
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.list_push_id, builder.func);
                let call = builder.ins().call(callee, &[list, value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListRange { dst, start, end } => {
                let start = builder.use_var(variables[start.0 as usize]);
                let end = builder.use_var(variables[end.0 as usize]);
                // Parity with the interpreter: `range(0, i64::MAX)` is an allocation
                // that either fails or takes the machine down. Checked before the
                // stub allocates.
                let (count, overflow) = builder.ins().ssub_overflow(end, start);
                let limit = builder.ins().iconst(cl::I64, MAX_RANGE_ITEMS);
                let too_many = builder.ins().icmp(IntCC::SignedGreaterThan, count, limit);
                let bad = builder.ins().bor(overflow, too_many);
                emit_guard(&mut builder, compiled, bad, "range limit exceeded")?;
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.list_range_id, builder.func);
                let call = builder.ins().call(callee, &[start, end]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListSumInt { dst, src } | Inst::ListSumFloat { dst, src } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let id = if matches!(inst, Inst::ListSumInt { .. }) {
                    compiled.list_sum_int_id
                } else {
                    compiled.list_sum_float_id
                };
                let callee = compiled.module.declare_func_in_func(id, builder.func);
                let call = builder.ins().call(callee, &[src]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrCmp { dst, lhs, rhs } => {
                let lhs = builder.use_var(variables[lhs.0 as usize]);
                let rhs = builder.use_var(variables[rhs.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_cmp_id, builder.func);
                let call = builder.ins().call(callee, &[lhs, rhs]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrChars { dst, src } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_chars_id, builder.func);
                let call = builder.ins().call(callee, &[src]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::IntToFloat { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let value = builder.ins().fcvt_from_sint(cl::F64, value);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::FloatToInt { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let value = builder.ins().fcvt_to_sint(cl::I64, value);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BoolToInt { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let value = builder.ins().uextend(cl::I64, value);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::FloatAbs { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let value = builder.ins().fabs(value);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::FieldStore {
                base,
                offset,
                value,
                ty,
            } => {
                let base = builder.use_var(variables[base.0 as usize]);
                let mut value = builder.use_var(variables[value.0 as usize]);
                if *ty == ElemType::Bool {
                    value = builder.ins().uextend(cl::I64, value);
                } else if *ty == ElemType::Float {
                    value = builder.ins().bitcast(cl::I64, MemFlags::new(), value);
                }
                builder
                    .ins()
                    .store(MemFlags::new(), value, base, *offset as i32);
            }
            Inst::StrFind {
                dst,
                src,
                start,
                needle,
            } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let start = builder.use_var(variables[start.0 as usize]);
                let needle = builder.use_var(variables[needle.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_find_id, builder.func);
                let call = builder.ins().call(callee, &[src, start, needle]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TcpListen { dst, addr } => {
                let addr = builder.use_var(variables[addr.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_listen_id, builder.func);
                let call = builder.ins().call(callee, &[addr]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TcpAccept { dst, listener } => {
                let listener = builder.use_var(variables[listener.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_accept_id, builder.func);
                let call = builder.ins().call(callee, &[listener]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TcpRead { dst, stream } => {
                let stream = builder.use_var(variables[stream.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_read_id, builder.func);
                let call = builder.ins().call(callee, &[stream]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TcpReadLine { dst, stream } => {
                let stream = builder.use_var(variables[stream.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_read_line_id, builder.func);
                let call = builder.ins().call(callee, &[stream]);
                let value = builder.inst_results(call)[0];
                // Same ceiling as the interpreter, so an endless line is an error
                // in both backends instead of an ever-growing allocation.
                emit_len_guard(
                    &mut builder,
                    compiled,
                    value,
                    MAX_TCP_LINE_BYTES,
                    "tcp_read_line limit exceeded",
                )?;
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TcpWrite { stream, data } => {
                let stream = builder.use_var(variables[stream.0 as usize]);
                let data = builder.use_var(variables[data.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_write_id, builder.func);
                builder.ins().call(callee, &[stream, data]);
            }
            Inst::TcpLocalAddr { dst, listener } => {
                let listener = builder.use_var(variables[listener.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_local_addr_id, builder.func);
                let call = builder.ins().call(callee, &[listener]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TcpClose { handle } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_close_id, builder.func);
                builder.ins().call(callee, &[handle]);
            }
            Inst::TcpNonblocking { handle, flag } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let mut flag = builder.use_var(variables[flag.0 as usize]);
                flag = builder.ins().uextend(cl::I64, flag);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_nonblocking_id, builder.func);
                builder.ins().call(callee, &[handle, flag]);
            }
            Inst::TcpAcceptOpt { dst, listener } => {
                let listener = builder.use_var(variables[listener.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_accept_opt_id, builder.func);
                let call = builder.ins().call(callee, &[listener]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::TcpReadOpt { dst, stream } => {
                let stream = builder.use_var(variables[stream.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.tcp_read_opt_id, builder.func);
                let call = builder.ins().call(callee, &[stream]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::HandleNew { dst, value, kind } => {
                let value = value.map(|value| builder.use_var(variables[value.0 as usize]));
                let id = match kind {
                    0 => compiled.shared_new_id,
                    1 | 2 => compiled.mutex_new_id,
                    3 => compiled.chan_new_id,
                    _ => unreachable!("handle kind"),
                };
                let callee = compiled.module.declare_func_in_func(id, builder.func);
                let call = if let Some(value) = value {
                    builder.ins().call(callee, &[value])
                } else {
                    builder.ins().call(callee, &[])
                };
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::HandleGet {
                dst,
                handle,
                elem,
                kind,
            } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let id = if *kind == 0 {
                    compiled.shared_get_id
                } else {
                    compiled.mutex_get_id
                };
                let callee = compiled.module.declare_func_in_func(id, builder.func);
                let call = builder.ins().call(callee, &[handle]);
                let raw = builder.inst_results(call)[0];
                let _ = elem;
                builder.def_var(variables[dst.0 as usize], raw);
            }
            Inst::HandleSet {
                handle,
                value,
                elem: _,
                kind: _,
            } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let value = builder.use_var(variables[value.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.mutex_set_id, builder.func);
                builder.ins().call(callee, &[handle, value]);
            }
            Inst::HandleLock { handle } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.mutex_lock_id, builder.func);
                builder.ins().call(callee, &[handle]);
            }
            Inst::HandleUnlock { handle } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.mutex_unlock_id, builder.func);
                builder.ins().call(callee, &[handle]);
            }
            Inst::HandleReadRaw { dst, handle } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let value = builder.ins().load(cl::I64, MemFlags::new(), handle, 8);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::HandleWriteRaw { handle, value } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let value = builder.use_var(variables[value.0 as usize]);
                builder.ins().store(MemFlags::new(), value, handle, 8);
            }
            Inst::HandleClone { handle, kind } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let offset = builder.ins().iconst(cl::I64, handle_ref_offset(*kind));
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.handle_clone_id, builder.func);
                builder.ins().call(callee, &[handle, offset]);
            }
            Inst::HandleWrap {
                dst,
                block,
                adt,
                arena,
            } => {
                let block = builder.use_var(variables[block.0 as usize]);
                let layout = compiled
                    .adts
                    .get(adt.0 as usize)
                    .ok_or_else(|| CodegenError::new("unknown ADT layout"))?;
                let size = builder
                    .ins()
                    .iconst(cl::I64, (8 + i64::from(layout.max_fields) * 8).max(8));
                let alloc = if *arena {
                    compiled.arena_alloc_id
                } else {
                    compiled.alloc_id
                };
                let alloc = compiled.module.declare_func_in_func(alloc, builder.func);
                let call = builder.ins().call(alloc, &[size]);
                let ptr = builder.inst_results(call)[0];
                let tag = builder.ins().iconst(cl::I64, 0);
                builder.ins().store(MemFlags::new(), tag, ptr, 0);
                builder.ins().store(MemFlags::new(), block, ptr, 8);
                builder.def_var(variables[dst.0 as usize], ptr);
            }
            Inst::HandleUnref { dst, handle, kind } => {
                let handle = builder.use_var(variables[handle.0 as usize]);
                let offset = builder.ins().iconst(cl::I64, handle_ref_offset(*kind));
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.handle_unref_id, builder.func);
                let call = builder.ins().call(callee, &[handle, offset]);
                let value = builder.inst_results(call)[0];
                let zero = builder.ins().icmp_imm(IntCC::NotEqual, value, 0);
                builder.def_var(variables[dst.0 as usize], zero);
            }
            Inst::ChanSend {
                chan,
                value,
                elem: _,
            } => {
                let chan = builder.use_var(variables[chan.0 as usize]);
                let value = builder.use_var(variables[value.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.chan_send_id, builder.func);
                builder.ins().call(callee, &[chan, value]);
            }
            Inst::ChanRecv { dst, chan, elem } => {
                let chan = builder.use_var(variables[chan.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.chan_recv_id, builder.func);
                let call = builder.ins().call(callee, &[chan]);
                let raw = builder.inst_results(call)[0];
                let _ = elem;
                builder.def_var(variables[dst.0 as usize], raw);
            }
            Inst::ToRaw { dst, src, ty } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let value = match ty {
                    ElemType::Float => builder.ins().bitcast(cl::I64, MemFlags::new(), src),
                    ElemType::Bool => builder.ins().uextend(cl::I64, src),
                    _ => src,
                };
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::SharedCopy { dst, src } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.shared_copy_str_id, builder.func);
                let call = builder.ins().call(callee, &[src]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::FromRaw { dst, src, ty } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let value = match ty {
                    ElemType::Float => builder.ins().bitcast(cl::F64, MemFlags::new(), src),
                    ElemType::Bool => builder.ins().ireduce(cl::I8, src),
                    _ => src,
                };
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrJoin {
                dst,
                list,
                separator,
            } => {
                let list = builder.use_var(variables[list.0 as usize]);
                let separator = builder.use_var(variables[separator.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_join_id, builder.func);
                let call = builder.ins().call(callee, &[list, separator]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrStartsWith { dst, text, pattern } => {
                let text = builder.use_var(variables[text.0 as usize]);
                let pattern = builder.use_var(variables[pattern.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_starts_id, builder.func);
                let call = builder.ins().call(callee, &[text, pattern]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrEndsWith { dst, text, pattern } => {
                let text = builder.use_var(variables[text.0 as usize]);
                let pattern = builder.use_var(variables[pattern.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_ends_id, builder.func);
                let call = builder.ins().call(callee, &[text, pattern]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrTrim { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_trim_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrSplitWhitespace { dst, text } => {
                let text = builder.use_var(variables[text.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_split_whitespace_id, builder.func);
                let call = builder.ins().call(callee, &[text]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrSplit {
                dst,
                text,
                separator,
            } => {
                let text = builder.use_var(variables[text.0 as usize]);
                let separator = builder.use_var(variables[separator.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_split_id, builder.func);
                let call = builder.ins().call(callee, &[text, separator]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrReplace {
                dst,
                text,
                from,
                to,
            } => {
                let text = builder.use_var(variables[text.0 as usize]);
                let from = builder.use_var(variables[from.0 as usize]);
                let to = builder.use_var(variables[to.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_replace_id, builder.func);
                let call = builder.ins().call(callee, &[text, from, to]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StrSlice {
                dst,
                src,
                start,
                end,
            } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let start = builder.use_var(variables[start.0 as usize]);
                let end = builder.use_var(variables[end.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.str_slice_id, builder.func);
                let call = builder.ins().call(callee, &[value, start, end]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ElfSection {
                dst,
                data,
                name,
                field,
            } => {
                let data = builder.use_var(variables[data.0 as usize]);
                let name = builder.use_var(variables[name.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.elf_section_id, builder.func);
                let call = builder.ins().call(callee, &[data, name]);
                let result = builder.inst_results(call)[0];
                let value =
                    builder
                        .ins()
                        .load(cl::I64, MemFlags::new(), result, i32::from(*field) * 8);
                let value = if *field == 0 {
                    builder.ins().ireduce(cl::I8, value)
                } else {
                    value
                };
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ElfIsValid { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.elf_is_valid_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ReadU32Le { dst, src, offset } | Inst::ReadU64Le { dst, src, offset } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let offset = builder.use_var(variables[offset.0 as usize]);
                let id = if matches!(inst, Inst::ReadU32Le { .. }) {
                    compiled.read_u32_id
                } else {
                    compiled.read_u64_id
                };
                let callee = compiled.module.declare_func_in_func(id, builder.func);
                let call = builder.ins().call(callee, &[value, offset]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::WriteU32Le {
                dst,
                src,
                offset,
                value,
            }
            | Inst::WriteU64Le {
                dst,
                src,
                offset,
                value,
            } => {
                let data = builder.use_var(variables[src.0 as usize]);
                let offset = builder.use_var(variables[offset.0 as usize]);
                let number = builder.use_var(variables[value.0 as usize]);
                let id = if matches!(inst, Inst::WriteU32Le { .. }) {
                    compiled.write_u32_id
                } else {
                    compiled.write_u64_id
                };
                let callee = compiled.module.declare_func_in_func(id, builder.func);
                let call = builder.ins().call(callee, &[data, offset, number]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::FmtFixed { dst, value, digits } => {
                let value = builder.use_var(variables[value.0 as usize]);
                let digits = builder.use_var(variables[digits.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.fmt_fixed_id, builder.func);
                let call = builder.ins().call(callee, &[value, digits]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ParseFloat { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.parse_float_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ParseInt { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.parse_int_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::Sleep { millis } => {
                let millis = builder.use_var(variables[millis.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.sleep_id, builder.func);
                builder.ins().call(callee, &[millis]);
            }
            Inst::Raise { signal } => {
                let signal = builder.use_var(variables[signal.0 as usize]);
                // Parity with the interpreter: SIGKILL and SIGSTOP cannot be caught,
                // so raising them takes down (or freezes) the whole process, and a
                // number outside 1..=SIGRTMAX is not a signal at all.
                let one = builder.ins().iconst(cl::I64, 1);
                let max = builder.ins().iconst(cl::I64, MAX_SIGNAL);
                let kill = builder.ins().iconst(cl::I64, 9);
                let stop = builder.ins().iconst(cl::I64, 19);
                let too_small = builder.ins().icmp(IntCC::SignedLessThan, signal, one);
                let too_large = builder.ins().icmp(IntCC::SignedGreaterThan, signal, max);
                let is_kill = builder.ins().icmp(IntCC::Equal, signal, kill);
                let is_stop = builder.ins().icmp(IntCC::Equal, signal, stop);
                let bad = builder.ins().bor(too_small, too_large);
                let bad = builder.ins().bor(bad, is_kill);
                let bad = builder.ins().bor(bad, is_stop);
                emit_guard(
                    &mut builder,
                    compiled,
                    bad,
                    "os_raise refuses an uncatchable signal",
                )?;
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.raise_id, builder.func);
                builder.ins().call(callee, &[signal]);
            }
            Inst::EnvGet { dst, name } => {
                let name = builder.use_var(variables[name.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.env_get_id, builder.func);
                let call = builder.ins().call(callee, &[name]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::FileExists { dst, path } => {
                let path = builder.use_var(variables[path.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.file_exists_id, builder.func);
                let call = builder.ins().call(callee, &[path]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BytesToDisplayStr { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.bytes_display_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::BoolToStr { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let value = builder.ins().uextend(cl::I64, value);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.bool_to_str_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::CharToStr { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.char_to_str_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::FloatToStr { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.float_to_str_id, builder.func);
                let call = builder.ins().call(callee, &[value]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListMake { dst, elem, elems } => {
                let size = builder.ins().iconst(cl::I64, 8 + (elems.len() as i64) * 8);
                let alloc = compiled
                    .module
                    .declare_func_in_func(compiled.alloc_id, builder.func);
                let call = builder.ins().call(alloc, &[size]);
                let ptr = builder.inst_results(call)[0];
                let len = builder.ins().iconst(cl::I64, elems.len() as i64);
                builder.ins().store(MemFlags::new(), len, ptr, 0);
                for (index, reg) in elems.iter().enumerate() {
                    let mut value = builder.use_var(variables[reg.0 as usize]);
                    if *elem == ElemType::Bool {
                        value = builder.ins().uextend(cl::I64, value);
                    }
                    builder
                        .ins()
                        .store(MemFlags::new(), value, ptr, 8 + (index as i32) * 8);
                }
                builder.def_var(variables[dst.0 as usize], ptr);
            }
            Inst::ListLen { dst, src } => {
                let ptr = builder.use_var(variables[src.0 as usize]);
                let value = builder.ins().load(cl::I64, MemFlags::new(), ptr, 0);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListIndex {
                dst,
                list,
                index,
                elem,
            } => {
                let list = builder.use_var(variables[list.0 as usize]);
                let index = builder.use_var(variables[index.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.list_get_id, builder.func);
                let call = builder.ins().call(callee, &[list, index]);
                let mut value = builder.inst_results(call)[0];
                if *elem == ElemType::Bool {
                    value = builder.ins().ireduce(cl::I8, value);
                } else if *elem == ElemType::Float {
                    value = builder.ins().bitcast(cl::F64, MemFlags::new(), value);
                }
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListIndexSafe {
                dst,
                list,
                index,
                elem,
            } => {
                let list = builder.use_var(variables[list.0 as usize]);
                let index = builder.use_var(variables[index.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.list_get_safe_id, builder.func);
                let call = builder.ins().call(callee, &[list, index]);
                let mut value = builder.inst_results(call)[0];
                if *elem == ElemType::Bool {
                    value = builder.ins().ireduce(cl::I8, value);
                } else if *elem == ElemType::Float {
                    value = builder.ins().bitcast(cl::F64, MemFlags::new(), value);
                }
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListConcat {
                dst,
                lhs,
                rhs,
                elem: _,
            } => {
                let lhs = builder.use_var(variables[lhs.0 as usize]);
                let rhs = builder.use_var(variables[rhs.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.list_concat_id, builder.func);
                let call = builder.ins().call(callee, &[lhs, rhs]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::ListSlice {
                dst,
                src,
                start,
                elem: _,
            } => {
                let list = builder.use_var(variables[src.0 as usize]);
                let start = builder.use_var(variables[start.0 as usize]);
                let callee = compiled
                    .module
                    .declare_func_in_func(compiled.list_slice_id, builder.func);
                let call = builder.ins().call(callee, &[list, start]);
                let value = builder.inst_results(call)[0];
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::RecordMake {
                dst,
                record,
                values,
            } => {
                let layout = compiled
                    .records
                    .get(record.0 as usize)
                    .ok_or_else(|| CodegenError::new("unknown record layout"))?;
                if layout.fields.len() != values.len() {
                    return Err(CodegenError::new("RecordMake: field mismatch"));
                }
                let size = builder
                    .ins()
                    .iconst(cl::I64, (layout.fields.len() as i64 * 8).max(8));
                let alloc = compiled
                    .module
                    .declare_func_in_func(compiled.alloc_id, builder.func);
                let call = builder.ins().call(alloc, &[size]);
                let ptr = builder.inst_results(call)[0];
                for (index, (field, reg)) in layout.fields.iter().zip(values.iter()).enumerate() {
                    let mut value = builder.use_var(variables[reg.0 as usize]);
                    if field.ty == ElemType::Bool {
                        value = builder.ins().uextend(cl::I64, value);
                    }
                    builder
                        .ins()
                        .store(MemFlags::new(), value, ptr, (index as i32) * 8);
                }
                builder.def_var(variables[dst.0 as usize], ptr);
            }
            Inst::BoxNew { dst, value, ty } => {
                let size = builder.ins().iconst(cl::I64, 8);
                let alloc = compiled
                    .module
                    .declare_func_in_func(compiled.alloc_id, builder.func);
                let call = builder.ins().call(alloc, &[size]);
                let ptr = builder.inst_results(call)[0];
                if let Some(value) = value {
                    let mut value = builder.use_var(variables[value.0 as usize]);
                    if *ty == Type::Bool {
                        value = builder.ins().uextend(cl::I64, value);
                    } else if *ty == Type::Float {
                        value = builder.ins().bitcast(cl::I64, MemFlags::new(), value);
                    }
                    builder.ins().store(MemFlags::new(), value, ptr, 0);
                }
                builder.def_var(variables[dst.0 as usize], ptr);
            }
            Inst::LoadRef { dst, ptr, ty } => {
                let ptr = builder.use_var(variables[ptr.0 as usize]);
                let raw = builder.ins().load(cl::I64, MemFlags::new(), ptr, 0);
                let value = match ty {
                    Type::Bool => builder.ins().ireduce(cl::I8, raw),
                    Type::Float => builder.ins().bitcast(cl::F64, MemFlags::new(), raw),
                    _ => raw,
                };
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::StoreRef { ptr, value, ty } => {
                let ptr = builder.use_var(variables[ptr.0 as usize]);
                let mut value = builder.use_var(variables[value.0 as usize]);
                if *ty == Type::Bool {
                    value = builder.ins().uextend(cl::I64, value);
                } else if *ty == Type::Float {
                    value = builder.ins().bitcast(cl::I64, MemFlags::new(), value);
                }
                builder.ins().store(MemFlags::new(), value, ptr, 0);
            }
            Inst::FieldLoad {
                dst,
                base,
                offset,
                ty,
            } => {
                let base = builder.use_var(variables[base.0 as usize]);
                let mut value = builder
                    .ins()
                    .load(cl::I64, MemFlags::new(), base, *offset as i32);
                if *ty == ElemType::Bool {
                    value = builder.ins().ireduce(cl::I8, value);
                } else if *ty == ElemType::Float {
                    value = builder.ins().bitcast(cl::F64, MemFlags::new(), value);
                }
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::AdtMake {
                dst,
                adt,
                variant,
                values,
            } => {
                let layout = compiled
                    .adts
                    .get(adt.0 as usize)
                    .ok_or_else(|| CodegenError::new("unknown ADT layout"))?;
                let Some(variant_layout) = layout.variants.get(*variant as usize) else {
                    return Err(CodegenError::new("unknown ADT variant"));
                };
                if variant_layout.fields.len() != values.len() {
                    return Err(CodegenError::new("AdtMake: field mismatch"));
                }
                let size = builder
                    .ins()
                    .iconst(cl::I64, (8 + i64::from(layout.max_fields) * 8).max(8));
                let alloc = compiled
                    .module
                    .declare_func_in_func(compiled.alloc_id, builder.func);
                let call = builder.ins().call(alloc, &[size]);
                let ptr = builder.inst_results(call)[0];
                let tag = builder.ins().iconst(cl::I64, i64::from(*variant));
                builder.ins().store(MemFlags::new(), tag, ptr, 0);
                for (index, (field, reg)) in
                    variant_layout.fields.iter().zip(values.iter()).enumerate()
                {
                    let mut value = builder.use_var(variables[reg.0 as usize]);
                    if *field == ElemType::Bool {
                        value = builder.ins().uextend(cl::I64, value);
                    }
                    builder
                        .ins()
                        .store(MemFlags::new(), value, ptr, 8 + (index as i32) * 8);
                }
                builder.def_var(variables[dst.0 as usize], ptr);
            }
            Inst::AdtTag { dst, src } => {
                let src = builder.use_var(variables[src.0 as usize]);
                let value = builder.ins().load(cl::I64, MemFlags::new(), src, 0);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::FuncAddr { dst, function } => {
                let id = *compiled.func_ids.get(function).ok_or_else(|| {
                    CodegenError::new(format!("unknown function `{function}` in IR"))
                })?;
                let callee = compiled.module.declare_func_in_func(id, builder.func);
                let addr = builder.ins().func_addr(cl::I64, callee);
                builder.def_var(variables[dst.0 as usize], addr);
            }
            Inst::CallIndirect {
                dst,
                callee,
                params,
                ret,
                args,
            } => {
                let callee = builder.use_var(variables[callee.0 as usize]);
                let args: Vec<Value> = args
                    .iter()
                    .map(|reg| builder.use_var(variables[reg.0 as usize]))
                    .collect();
                let sig = signature(params, *ret);
                let sig = builder.import_signature(sig);
                let call = builder.ins().call_indirect(sig, callee, &args);
                if let Some(dst) = dst {
                    let result = builder.inst_results(call).first().copied().ok_or_else(|| {
                        CodegenError::new("indirect function did not return a value")
                    })?;
                    builder.def_var(variables[dst.0 as usize], result);
                }
            }
            Inst::Call {
                dst,
                function: name,
                args,
            } => {
                let args: Vec<Value> = args
                    .iter()
                    .map(|reg| builder.use_var(variables[reg.0 as usize]))
                    .collect();
                let callee = if name == "pl_println_int" {
                    compiled
                        .module
                        .declare_func_in_func(compiled.print_int_id, builder.func)
                } else if name == "pl_read_stdin" {
                    compiled
                        .module
                        .declare_func_in_func(compiled.read_stdin_id, builder.func)
                } else {
                    let id = *compiled.func_ids.get(name).ok_or_else(|| {
                        CodegenError::new(format!("unknown function `{name}` in IR"))
                    })?;
                    compiled.module.declare_func_in_func(id, builder.func)
                };
                let call = builder.ins().call(callee, &args);
                if let Some(dst) = dst {
                    let result = builder
                        .inst_results(call)
                        .first()
                        .copied()
                        .ok_or_else(|| CodegenError::new("function did not return a value"))?;
                    if name == "pl_read_stdin" {
                        // Parity with `read_stdin_bytes`, same caveat as `read_file`.
                        emit_len_guard(
                            &mut builder,
                            compiled,
                            result,
                            MAX_FILE_BYTES,
                            "read_stdin_bytes limit exceeded",
                        )?;
                    }
                    builder.def_var(variables[dst.0 as usize], result);
                }
            }
            Inst::PrintStr(text) => {
                let data_id = *compiled
                    .data_ids
                    .get(text)
                    .ok_or_else(|| CodegenError::new("string is not declared"))?;
                let global = compiled.module.declare_data_in_func(data_id, builder.func);
                let ptr = builder.ins().global_value(cl::I64, global);
                let ptr = builder.ins().iadd_imm(ptr, 8);
                let len = builder.ins().iconst(cl::I64, text.len() as i64);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.print_id, builder.func);
                builder.ins().call(print, &[ptr, len]);
            }
            Inst::PrintStrValue(reg) => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.println_str_id, builder.func);
                builder.ins().call(print, &[value]);
            }
            Inst::PrintValue { reg, ty } => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let id = match ty {
                    Type::Int => compiled.int_to_str_id,
                    Type::Float => compiled.float_to_str_id,
                    Type::Bool => compiled.bool_to_str_id,
                    Type::Str => compiled.str_len_id,
                    Type::Char => compiled.char_to_str_id,
                    Type::Bytes => compiled.bytes_display_id,
                    _ => unreachable!("print type"),
                };
                let value = if *ty == Type::Str {
                    value
                } else {
                    let value = if *ty == Type::Bool {
                        builder.ins().uextend(cl::I64, value)
                    } else {
                        value
                    };
                    let callee = compiled.module.declare_func_in_func(id, builder.func);
                    let call = builder.ins().call(callee, &[value]);
                    builder.inst_results(call)[0]
                };
                let len = builder.ins().load(cl::I64, MemFlags::new(), value, 0);
                let ptr = builder.ins().iadd_imm(value, 8);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.print_id, builder.func);
                builder.ins().call(print, &[ptr, len]);
            }
            Inst::Panic(reg) => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let panic = compiled
                    .module
                    .declare_func_in_func(compiled.panic_id, builder.func);
                builder.ins().call(panic, &[value]);
            }
            Inst::Exit(reg) => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let exit = compiled
                    .module
                    .declare_func_in_func(compiled.exit_id, builder.func);
                builder.ins().call(exit, &[value]);
            }
            Inst::PrintInt(reg) => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.print_int_id, builder.func);
                builder.ins().call(print, &[value]);
            }
            Inst::PrintChar(reg) => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.print_char_id, builder.func);
                builder.ins().call(print, &[value]);
            }
            Inst::PrintFloat(reg) => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.print_float_id, builder.func);
                builder.ins().call(print, &[value]);
            }
            Inst::PrintBytes(reg) => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.println_bytes_id, builder.func);
                builder.ins().call(print, &[value]);
            }
            Inst::Label(_) => unreachable!("handled above"),
            Inst::Jump(label) => {
                let block = *blocks
                    .get(&label.0)
                    .ok_or_else(|| CodegenError::new("branch to an unknown label"))?;
                builder.ins().jump(block, &[]);
                filled = true;
            }
            Inst::BrIf {
                cond,
                then_label,
                else_label,
            } => {
                let cond = builder.use_var(variables[cond.0 as usize]);
                let then_block = *blocks
                    .get(&then_label.0)
                    .ok_or_else(|| CodegenError::new("no then label"))?;
                let else_block = *blocks
                    .get(&else_label.0)
                    .ok_or_else(|| CodegenError::new("no else label"))?;
                builder.ins().brif(cond, then_block, &[], else_block, &[]);
                filled = true;
            }
            Inst::Return(value) => {
                let value = match value {
                    Some(reg) => builder.use_var(variables[reg.0 as usize]),
                    None => builder.ins().iconst(cl::I64, 0),
                };
                let trace_leave = compiled
                    .module
                    .declare_func_in_func(compiled.trace_leave_id, builder.func);
                builder.ins().call(trace_leave, &[]);
                builder.ins().return_(&[value]);
                filled = true;
            }
        }
    }

    builder.seal_all_blocks();
    compiled
        .module
        .define_function(func_id, &mut ctx)
        .map_err(|error| {
            CodegenError::new(format!("failed to compile `{}`: {error}", function.name))
        })?;
    Ok(())
}

fn emit_binary(
    builder: &mut FunctionBuilder<'_>,
    op: BinaryOp,
    ty: Type,
    left: Value,
    right: Value,
) -> Value {
    match (op, ty) {
        (BinaryOp::Add, Type::Int) => builder.ins().iadd(left, right),
        (BinaryOp::Sub, Type::Int) => builder.ins().isub(left, right),
        (BinaryOp::Mul, Type::Int) => builder.ins().imul(left, right),
        (BinaryOp::Div, Type::Int) => builder.ins().sdiv(left, right),
        (BinaryOp::Mod, Type::Int) => builder.ins().srem(left, right),
        (BinaryOp::BitAnd, Type::Int) => builder.ins().band(left, right),
        (BinaryOp::BitOr, Type::Int) => builder.ins().bor(left, right),
        (BinaryOp::Shl, Type::Int) => builder.ins().ishl(left, right),
        (BinaryOp::Shr, Type::Int) => builder.ins().sshr(left, right),
        (BinaryOp::Add, Type::Float) => builder.ins().fadd(left, right),
        (BinaryOp::Sub, Type::Float) => builder.ins().fsub(left, right),
        (BinaryOp::Mul, Type::Float) => builder.ins().fmul(left, right),
        (BinaryOp::Div, Type::Float) => builder.ins().fdiv(left, right),
        (BinaryOp::Eq, Type::Float) => builder.ins().fcmp(FloatCC::Equal, left, right),
        (BinaryOp::NotEq, Type::Float) => builder.ins().fcmp(FloatCC::NotEqual, left, right),
        (BinaryOp::Lt, Type::Float) => builder.ins().fcmp(FloatCC::LessThan, left, right),
        (BinaryOp::Gt, Type::Float) => builder.ins().fcmp(FloatCC::GreaterThan, left, right),
        (BinaryOp::Le, Type::Float) => builder.ins().fcmp(FloatCC::LessThanOrEqual, left, right),
        (BinaryOp::Ge, Type::Float) => builder.ins().fcmp(FloatCC::GreaterThanOrEqual, left, right),
        (BinaryOp::Eq, Type::Char) => builder.ins().icmp(IntCC::Equal, left, right),
        (BinaryOp::NotEq, Type::Char) => builder.ins().icmp(IntCC::NotEqual, left, right),
        (BinaryOp::Lt, Type::Char) => builder.ins().icmp(IntCC::SignedLessThan, left, right),
        (BinaryOp::Gt, Type::Char) => builder.ins().icmp(IntCC::SignedGreaterThan, left, right),
        (BinaryOp::Le, Type::Char) => builder
            .ins()
            .icmp(IntCC::SignedLessThanOrEqual, left, right),
        (BinaryOp::Ge, Type::Char) => {
            builder
                .ins()
                .icmp(IntCC::SignedGreaterThanOrEqual, left, right)
        }
        (BinaryOp::And, Type::Bool) => builder.ins().band(left, right),
        (BinaryOp::Or, Type::Bool) => builder.ins().bor(left, right),
        (op, _) => {
            let condition = match op {
                BinaryOp::Eq => IntCC::Equal,
                BinaryOp::NotEq => IntCC::NotEqual,
                BinaryOp::Lt => IntCC::SignedLessThan,
                BinaryOp::Gt => IntCC::SignedGreaterThan,
                BinaryOp::Le => IntCC::SignedLessThanOrEqual,
                BinaryOp::Ge => IntCC::SignedGreaterThanOrEqual,
                _ => IntCC::Equal,
            };
            builder.ins().icmp(condition, left, right)
        }
    }
}

// ---------------------------------------------------------------------
// Minimal ELF linker
// ---------------------------------------------------------------------

/// Trap raised after `pl_panic` printed its message.
///
/// `pl_panic` exits the process, so this only marks the unreachable fall-through
/// path of a guard.
const PANIC_TRAP: TrapCode = TrapCode::unwrap_user(0x10);

/// Mirrors `MAX_FILE_BYTES` in `pl-interp`.
const MAX_FILE_BYTES: i64 = 512 * 1024 * 1024;

/// Mirrors `MAX_TCP_LINE_BYTES` in `pl-interp`.
const MAX_TCP_LINE_BYTES: i64 = 1024 * 1024;

/// Largest list `range` will build in one go.
///
/// Must match `MAX_RANGE_ITEMS` in `pl-interp`; the differential test only covers
/// programs that exist as examples, so the two backends are kept in step by these
/// mirrored constants plus the guard tests in both crates.
const MAX_RANGE_ITEMS: i64 = 1_000_000;

/// Linux `SIGRTMAX` on x86-64 and aarch64.
///
/// Mirrors the `1..=SIGRTMAX` check in `pl-interp`'s `os_raise`.
const MAX_SIGNAL: i64 = 64;

const ELF_BASE: u64 = 0x400000;
const ELF_TEXT_OFFSET: u64 = 0x1000;
const RUNTIME_BASE: u64 = 0x0100_0000;
const RUNTIME_GLOBALS_SIZE: u64 = 24 + 4096 * 8 + 128 + 16 * 1024 + 256 + 8192;
// Runtime globals: shared epoll reactor cache lives in the free tail.
const RUNTIME_EPOLL_CACHED_FD: usize = 0xE108;
const HEAP_SIZE: u64 = 16 * 1024 * 1024;

const RUNTIME_STUBS: &[u8] = include_bytes!("../runtime/stubs.bin");
const RUNTIME_STUBS_AARCH64: &[u8] = include_bytes!("../runtime/stubs_aarch64.bin");

struct StubLayout {
    bytes: &'static [u8],
    print: usize,
    print_int: usize,
    println_str: Option<usize>,
    str_concat: Option<usize>,
    str_eq: Option<usize>,
    str_len: Option<usize>,
    alloc: Option<usize>,
    free: usize,
    list_get: Option<usize>,
    list_concat: Option<usize>,
    args_list: Option<usize>,
    panic: usize,
    exit: usize,
    trace_enter: usize,
    trace_leave: usize,
    list_slice: usize,
    print_char: usize,
    int_to_str: usize,
    int_fmt: usize,
    bool_to_str: usize,
    char_to_str: usize,
    print_float: usize,
    float_to_str: usize,
    bytes_get: usize,
    bytes_slice: usize,
    bytes_patch: usize,
    bytes_to_str: usize,
    bytes_display: usize,
    println_bytes: usize,
    read_file: usize,
    read_stdin: usize,
    write_file: usize,
    file_exists: usize,
    env_get: usize,
    raise: usize,
    sleep: usize,
    str_starts: usize,
    str_ends: usize,
    str_trim: usize,
    parse_int: usize,
    parse_float: usize,
    fmt_fixed: usize,
    read_u32: usize,
    read_u64: usize,
    write_u32: usize,
    write_u64: usize,
    elf_is_valid: usize,
    elf_section: usize,
    str_slice: usize,
    str_replace: usize,
    str_split: usize,
    str_split_whitespace: usize,
    spawn_begin: usize,
    task_return: usize,
    task_await: usize,
    task_self: usize,
    task_cancel: usize,
    task_release: usize,
    list_reverse: usize,
    list_take: usize,
    list_drop: usize,
    list_push: usize,
    list_range: usize,
    list_sum_int: usize,
    list_sum_float: usize,
    str_cmp: usize,
    str_chars: usize,
    str_join: usize,
    str_find: usize,
    tcp_listen: usize,
    tcp_accept: usize,
    tcp_read: usize,
    tcp_read_line: usize,
    tcp_write: usize,
    tcp_local_addr: usize,
    tcp_close: usize,
    tcp_nonblocking: usize,
    tcp_accept_opt: usize,
    tcp_read_opt: usize,
    shared_new: usize,
    shared_get: usize,
    mutex_new: usize,
    mutex_get: usize,
    mutex_set: usize,
    mutex_lock: usize,
    mutex_unlock: usize,
    chan_new: usize,
    chan_send: usize,
    chan_recv: usize,
    handle_clone: usize,
    handle_unref: usize,
    shared_copy_str: usize,
    arena_alloc: usize,
    arena_clone_str: usize,
    arena_free: usize,
    heap_clone_str: usize,
    list_get_safe: usize,
}

include!("../runtime/offsets.rs");

impl Target {
    fn stubs(self) -> &'static StubLayout {
        match self {
            Target::X86_64 => &X86_STUBS,
            Target::Aarch64 => &AARCH64_STUBS,
        }
    }
}

struct LinkSection {
    index: SectionIndex,
    kind: SectionKind,
    align: u64,
    size: u64,
    file_offset: usize,
    address: u64,
    data: Vec<u8>,
    relocations: Vec<(u64, object::Relocation)>,
    undefined: bool,
}

fn link_object(
    object_bytes: &[u8],
    target: Target,
    debug_functions: &[DebugFunction],
) -> Result<Vec<u8>, CodegenError> {
    let file = object::File::parse(object_bytes)
        .map_err(|error| CodegenError::new(format!("object parse: {error}")))?;

    let mut sections = Vec::new();
    for section in file.sections() {
        let index = section.index();
        let kind = section.kind();
        let data = section.data().map_err(|error| {
            CodegenError::new(format!(
                "section {} data: {error}",
                section.name().unwrap_or("?")
            ))
        })?;
        let relocations: Vec<(u64, object::Relocation)> = section.relocations().collect();
        let size = section.size();
        let align = section.align().max(1);
        let include = matches!(
            kind,
            SectionKind::Text | SectionKind::Data | SectionKind::ReadOnlyData
        ) || (kind == SectionKind::UninitializedData && size > 0);
        sections.push(LinkSection {
            index,
            kind,
            align,
            size,
            file_offset: 0,
            address: 0,
            data: data.to_vec(),
            relocations,
            undefined: !include,
        });
    }

    let stubs = target.stubs();
    let mut output = vec![0u8; ELF_TEXT_OFFSET as usize];
    let start_address = ELF_BASE + ELF_TEXT_OFFSET;
    output.extend_from_slice(stubs.bytes);
    let print_address = start_address + stubs.print as u64;
    let print_int_address = start_address + stubs.print_int as u64;
    let panic_address = start_address + stubs.panic as u64;
    let exit_address = start_address + stubs.exit as u64;

    for section in sections
        .iter_mut()
        .filter(|section| section.kind == SectionKind::Text)
    {
        align_output(&mut output, section.align);
        section.file_offset = output.len();
        section.address = ELF_BASE + output.len() as u64;
        output.extend_from_slice(&section.data);
    }
    let text_end = output.len();

    let has_data_sections = sections.iter().any(|section| {
        matches!(section.kind, SectionKind::Data | SectionKind::ReadOnlyData)
            && !section.data.is_empty()
    });
    let has_bss = sections
        .iter()
        .any(|section| section.kind == SectionKind::UninitializedData && section.size > 0);
    let has_rw = has_data_sections || has_bss;
    let mut data_start = text_end;
    if has_rw {
        data_start = align_output(&mut output, 0x1000);
        for section in sections
            .iter_mut()
            .filter(|section| matches!(section.kind, SectionKind::Data | SectionKind::ReadOnlyData))
        {
            align_output(&mut output, section.align);
            section.file_offset = output.len();
            section.address = ELF_BASE + output.len() as u64;
            output.extend_from_slice(&section.data);
        }
    }

    let bss_start_file = output.len();
    let bss_start_addr = ELF_BASE + bss_start_file as u64;
    let mut bss_end = (output.len() as u64 + ELF_BASE).max(ELF_BASE + data_start as u64);
    for section in sections
        .iter_mut()
        .filter(|section| section.kind == SectionKind::UninitializedData && section.size > 0)
    {
        let aligned = align_output(&mut output, section.align);
        section.file_offset = aligned;
        section.address = ELF_BASE + aligned as u64;
        bss_end = section.address + section.size;
    }

    if bss_end > RUNTIME_BASE {
        return Err(CodegenError::new(
            "program data overlaps the runtime segment",
        ));
    }
    let program_data_end = output.len();
    let runtime_offset = align_output(&mut output, 0x1000);
    let heap_start = RUNTIME_BASE + RUNTIME_GLOBALS_SIZE;
    let mut runtime_globals = Vec::with_capacity(RUNTIME_GLOBALS_SIZE as usize);
    runtime_globals.extend_from_slice(&heap_start.to_le_bytes());
    runtime_globals.extend_from_slice(&(heap_start + HEAP_SIZE).to_le_bytes());
    runtime_globals.resize(RUNTIME_GLOBALS_SIZE as usize, 0);
    // -1 means "no cached epoll registration yet".
    runtime_globals[RUNTIME_EPOLL_CACHED_FD..RUNTIME_EPOLL_CACHED_FD + 8]
        .copy_from_slice(&(-1i64).to_le_bytes());
    output.extend_from_slice(&runtime_globals);

    let mut symbol_addresses = HashMap::new();
    for symbol in file.symbols() {
        let Some(section_index) = symbol.section_index() else {
            continue;
        };
        let Some(section) = sections
            .iter()
            .find(|section| section.index == section_index)
        else {
            continue;
        };
        symbol_addresses.insert(symbol.index(), section.address + symbol.address());
    }

    let mut externals = HashMap::new();
    externals.insert("_start".to_string(), start_address);
    externals.insert("pl_print".to_string(), print_address);
    externals.insert("pl_println_int".to_string(), print_int_address);
    externals.insert("pl_panic".to_string(), panic_address);
    externals.insert("pl_exit".to_string(), exit_address);
    externals.insert(
        "pl_trace_enter".to_string(),
        start_address + stubs.trace_enter as u64,
    );
    externals.insert(
        "pl_trace_leave".to_string(),
        start_address + stubs.trace_leave as u64,
    );
    for (name, offset) in [
        ("pl_println_str", stubs.println_str),
        ("pl_str_concat", stubs.str_concat),
        ("pl_str_eq", stubs.str_eq),
        ("pl_str_len", stubs.str_len),
        ("pl_alloc", stubs.alloc),
        ("pl_free", Some(stubs.free)),
        ("pl_list_get", stubs.list_get),
        ("pl_list_concat", stubs.list_concat),
        ("pl_list_slice", Some(stubs.list_slice)),
        ("pl_list_get_safe", Some(stubs.list_get_safe)),
        ("pl_println_char", Some(stubs.print_char)),
        ("pl_int_to_str", Some(stubs.int_to_str)),
        ("pl_int_fmt", Some(stubs.int_fmt)),
        ("pl_bool_to_str", Some(stubs.bool_to_str)),
        ("pl_char_to_str", Some(stubs.char_to_str)),
        ("pl_println_float", Some(stubs.print_float)),
        ("pl_float_to_str", Some(stubs.float_to_str)),
        ("pl_bytes_get", Some(stubs.bytes_get)),
        ("pl_bytes_slice", Some(stubs.bytes_slice)),
        ("pl_bytes_patch", Some(stubs.bytes_patch)),
        ("pl_bytes_to_str", Some(stubs.bytes_to_str)),
        ("pl_bytes_display", Some(stubs.bytes_display)),
        ("pl_println_bytes", Some(stubs.println_bytes)),
        ("pl_read_file", Some(stubs.read_file)),
        ("pl_read_stdin", Some(stubs.read_stdin)),
        ("pl_write_file", Some(stubs.write_file)),
        ("pl_file_exists", Some(stubs.file_exists)),
        ("pl_env_get", Some(stubs.env_get)),
        ("pl_raise", Some(stubs.raise)),
        ("pl_sleep", Some(stubs.sleep)),
        ("pl_str_starts", Some(stubs.str_starts)),
        ("pl_str_ends", Some(stubs.str_ends)),
        ("pl_str_trim", Some(stubs.str_trim)),
        ("pl_parse_int", Some(stubs.parse_int)),
        ("pl_parse_float", Some(stubs.parse_float)),
        ("pl_fmt_fixed", Some(stubs.fmt_fixed)),
        ("pl_read_u32", Some(stubs.read_u32)),
        ("pl_read_u64", Some(stubs.read_u64)),
        ("pl_write_u32", Some(stubs.write_u32)),
        ("pl_write_u64", Some(stubs.write_u64)),
        ("pl_elf_is_valid", Some(stubs.elf_is_valid)),
        ("pl_elf_section", Some(stubs.elf_section)),
        ("pl_str_slice", Some(stubs.str_slice)),
        ("pl_str_replace", Some(stubs.str_replace)),
        ("pl_str_split", Some(stubs.str_split)),
        ("pl_str_split_whitespace", Some(stubs.str_split_whitespace)),
        ("pl_spawn_begin", Some(stubs.spawn_begin)),
        ("pl_task_return", Some(stubs.task_return)),
        ("pl_task_await", Some(stubs.task_await)),
        ("pl_task_self", Some(stubs.task_self)),
        ("pl_task_cancel", Some(stubs.task_cancel)),
        ("pl_task_release", Some(stubs.task_release)),
        ("pl_list_reverse", Some(stubs.list_reverse)),
        ("pl_list_take", Some(stubs.list_take)),
        ("pl_list_drop", Some(stubs.list_drop)),
        ("pl_list_push", Some(stubs.list_push)),
        ("pl_list_range", Some(stubs.list_range)),
        ("pl_list_sum_int", Some(stubs.list_sum_int)),
        ("pl_list_sum_float", Some(stubs.list_sum_float)),
        ("pl_str_cmp", Some(stubs.str_cmp)),
        ("pl_str_chars", Some(stubs.str_chars)),
        ("pl_str_join", Some(stubs.str_join)),
        ("pl_str_find", Some(stubs.str_find)),
        ("pl_tcp_listen", Some(stubs.tcp_listen)),
        ("pl_tcp_accept", Some(stubs.tcp_accept)),
        ("pl_tcp_read", Some(stubs.tcp_read)),
        ("pl_tcp_read_line", Some(stubs.tcp_read_line)),
        ("pl_tcp_write", Some(stubs.tcp_write)),
        ("pl_tcp_local_addr", Some(stubs.tcp_local_addr)),
        ("pl_tcp_close", Some(stubs.tcp_close)),
        ("pl_tcp_nonblocking", Some(stubs.tcp_nonblocking)),
        ("pl_tcp_accept_opt", Some(stubs.tcp_accept_opt)),
        ("pl_tcp_read_opt", Some(stubs.tcp_read_opt)),
        ("pl_shared_new", Some(stubs.shared_new)),
        ("pl_shared_get", Some(stubs.shared_get)),
        ("pl_mutex_new", Some(stubs.mutex_new)),
        ("pl_mutex_get", Some(stubs.mutex_get)),
        ("pl_mutex_set", Some(stubs.mutex_set)),
        ("pl_mutex_lock", Some(stubs.mutex_lock)),
        ("pl_mutex_unlock", Some(stubs.mutex_unlock)),
        ("pl_chan_new", Some(stubs.chan_new)),
        ("pl_chan_send", Some(stubs.chan_send)),
        ("pl_chan_recv", Some(stubs.chan_recv)),
        ("pl_handle_clone", Some(stubs.handle_clone)),
        ("pl_handle_unref", Some(stubs.handle_unref)),
        ("pl_shared_copy_str", Some(stubs.shared_copy_str)),
        ("pl_arena_alloc", Some(stubs.arena_alloc)),
        ("pl_arena_clone_str", Some(stubs.arena_clone_str)),
        ("pl_arena_free", Some(stubs.arena_free)),
        ("pl_heap_clone_str", Some(stubs.heap_clone_str)),
        ("pl_args_list", stubs.args_list),
    ] {
        if let Some(offset) = offset {
            externals.insert(name.to_string(), start_address + offset as u64);
        }
    }
    let entry_address = file
        .symbols()
        .find(|symbol| symbol.name().ok() == Some("__pl_entry"))
        .map(|symbol| {
            let section_index = symbol
                .section_index()
                .ok_or_else(|| CodegenError::new("__pl_entry has no section"))?;
            let section = sections
                .iter()
                .find(|section| section.index == section_index)
                .ok_or_else(|| CodegenError::new("__pl_entry section not found"))?;
            Ok::<u64, CodegenError>(section.address + symbol.address())
        })
        .transpose()?
        .ok_or_else(|| CodegenError::new("object has no `__pl_entry` symbol"))?;

    match target {
        Target::X86_64 => {
            // rel32 field of the __pl_entry call in _start.
            let call_offset = ELF_TEXT_OFFSET as usize + X86_ENTRY_CALL_OFFSET;
            let next_ip = start_address as i64 + X86_ENTRY_CALL_OFFSET as i64 + 4;
            let displacement = entry_address as i64 - next_ip;
            let displacement = i32::try_from(displacement)
                .map_err(|_| CodegenError::new("__pl_entry is too far from _start"))?;
            output[call_offset..call_offset + 4].copy_from_slice(&displacement.to_le_bytes());
        }
        Target::Aarch64 => {
            // bl __pl_entry instruction in _start; pc = instruction address.
            let call_offset = ELF_TEXT_OFFSET as usize + AARCH64_ENTRY_CALL_OFFSET;
            let delta = (entry_address as i64
                - (start_address as i64 + AARCH64_ENTRY_CALL_OFFSET as i64))
                >> 2;
            if !(-(1i64 << 25)..(1i64 << 25)).contains(&delta) {
                return Err(CodegenError::new("__pl_entry is too far from _start"));
            }
            let mut word = u32::from_le_bytes(
                output[call_offset..call_offset + 4]
                    .try_into()
                    .expect("instruction"),
            );
            word = (word & !0x03ff_ffff) | (delta as u32 & 0x03ff_ffff);
            output[call_offset..call_offset + 4].copy_from_slice(&word.to_le_bytes());
        }
    }

    let mut symbol_names = HashMap::new();
    for symbol in file.symbols() {
        if let Ok(name) = symbol.name() {
            symbol_names.insert(symbol.index(), name.to_string());
        }
    }

    let mut debug_addresses = HashMap::new();
    for symbol in file.symbols() {
        let Ok(name) = symbol.name() else {
            continue;
        };
        let Some(address) = symbol_addresses.get(&symbol.index()).copied() else {
            continue;
        };
        debug_addresses.insert(name.to_string(), (address, symbol.size()));
    }
    let debug = dwarf::build(debug_functions, &debug_addresses).map_err(CodegenError::new)?;

    let mut section_addresses = HashMap::new();
    for section in &sections {
        section_addresses.insert(section.index, section.address);
    }

    for section in &sections {
        if section.undefined {
            continue;
        }
        let mut data = section.data.clone();
        for (offset, relocation) in &section.relocations {
            let symbol_value = match relocation.target() {
                RelocationTarget::Symbol(index) => {
                    resolve_symbol(index, &symbol_addresses, &symbol_names, &externals)?
                }
                RelocationTarget::Section(index) => *section_addresses
                    .get(&index)
                    .ok_or_else(|| CodegenError::new("relocation section not found"))?,
                RelocationTarget::Absolute => 0,
                _ => {
                    return Err(CodegenError::new("unknown relocation target"));
                }
            };
            let place = section.address + offset;
            apply_relocation(
                &mut data,
                *offset as usize,
                relocation,
                target,
                symbol_value,
                place,
            )?;
        }
        let start = section.file_offset;
        output[start..start + data.len()].copy_from_slice(&data);
    }

    let mut segments = vec![ProgramSegment {
        offset: 0,
        vaddr: ELF_BASE,
        file_size: text_end as u64,
        mem_size: text_end as u64,
        flags: 5, // R | X
    }];
    if has_rw {
        let rw_file_size = (program_data_end as u64).saturating_sub(data_start as u64);
        let rw_mem_size = bss_end
            .saturating_sub(ELF_BASE + data_start as u64)
            .max(rw_file_size);
        segments.push(ProgramSegment {
            offset: data_start as u64,
            vaddr: ELF_BASE + data_start as u64,
            file_size: rw_file_size,
            mem_size: rw_mem_size,
            flags: 6, // R | W
        });
    }
    segments.push(ProgramSegment {
        offset: runtime_offset as u64,
        vaddr: RUNTIME_BASE,
        file_size: RUNTIME_GLOBALS_SIZE,
        mem_size: RUNTIME_GLOBALS_SIZE + HEAP_SIZE,
        flags: 6, // R | W
    });

    let mut symtab = vec![0u8; 24];
    let mut strtab = vec![0u8];
    for symbol in file.symbols() {
        let Ok(name) = symbol.name() else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let Some(section_index) = symbol.section_index() else {
            continue;
        };
        let Some(section) = sections
            .iter()
            .find(|section| section.index == section_index)
        else {
            continue;
        };
        let (shndx, info) = match section.kind {
            SectionKind::Text => (1u16, 0x12u8), // GLOBAL | FUNC
            SectionKind::Data | SectionKind::ReadOnlyData => (2u16, 0x11u8), // OBJECT
            SectionKind::UninitializedData => (3u16, 0x11u8),
            _ => continue,
        };
        let name_offset = strtab.len() as u32;
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
        symtab.extend_from_slice(&name_offset.to_le_bytes());
        symtab.push(info);
        symtab.push(0);
        symtab.extend_from_slice(&shndx.to_le_bytes());
        symtab.extend_from_slice(&(section.address + symbol.address()).to_le_bytes());
        symtab.extend_from_slice(&symbol.size().to_le_bytes());
    }

    let symtab_offset = align_output(&mut output, 8);
    output.extend_from_slice(&symtab);
    let strtab_offset = output.len();
    output.extend_from_slice(&strtab);

    let debug_info_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.info);
    let debug_abbrev_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.abbrev);
    let debug_line_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.line);
    let debug_line_str_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.line_str);
    let debug_str_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.str);

    let mut shstrtab = vec![0u8];
    let text_name = add_section_name(&mut shstrtab, ".text");
    let data_name = add_section_name(&mut shstrtab, ".data");
    let bss_name = add_section_name(&mut shstrtab, ".bss");
    let runtime_name = add_section_name(&mut shstrtab, ".runtime");
    let heap_name = add_section_name(&mut shstrtab, ".heap");
    let symtab_name = add_section_name(&mut shstrtab, ".symtab");
    let strtab_name = add_section_name(&mut shstrtab, ".strtab");
    let debug_info_name = add_section_name(&mut shstrtab, ".debug_info");
    let debug_abbrev_name = add_section_name(&mut shstrtab, ".debug_abbrev");
    let debug_line_name = add_section_name(&mut shstrtab, ".debug_line");
    let debug_line_str_name = add_section_name(&mut shstrtab, ".debug_line_str");
    let debug_str_name = add_section_name(&mut shstrtab, ".debug_str");
    let shstrtab_name = add_section_name(&mut shstrtab, ".shstrtab");
    let shstrtab_offset = output.len();
    output.extend_from_slice(&shstrtab);
    let shoff = align_output(&mut output, 8);

    let bss_size = bss_end.saturating_sub(bss_start_addr);
    // The order is fixed: 0 null, 1 .text, 2 .data, 3 .bss,
    // 4 .runtime, 5 .heap, 6 .symtab, 7 .strtab,
    // 8 .debug_info, 9 .debug_abbrev, 10 .debug_line,
    // 11 .debug_line_str, 12 .debug_str, 13 .shstrtab.
    let strtab_section_index = 7u32;
    let shstrtab_section_index = 13u16;
    let headers = [
        SectionHeader {
            name: 0,
            sh_type: 0,
            flags: 0,
            addr: 0,
            offset: 0,
            size: 0,
            link: 0,
            info: 0,
            align: 0,
            entsize: 0,
        },
        SectionHeader {
            name: text_name,
            sh_type: 1,
            flags: 0x6,
            addr: ELF_BASE + ELF_TEXT_OFFSET,
            offset: ELF_TEXT_OFFSET,
            size: (text_end as u64).saturating_sub(ELF_TEXT_OFFSET),
            link: 0,
            info: 0,
            align: 16,
            entsize: 0,
        },
        SectionHeader {
            name: data_name,
            sh_type: 1,
            flags: 0x3,
            addr: ELF_BASE + data_start as u64,
            offset: data_start as u64,
            size: (program_data_end as u64).saturating_sub(data_start as u64),
            link: 0,
            info: 0,
            align: 8,
            entsize: 0,
        },
        SectionHeader {
            name: bss_name,
            sh_type: 8,
            flags: 0x3,
            addr: bss_start_addr,
            offset: bss_start_file as u64,
            size: bss_size,
            link: 0,
            info: 0,
            align: 8,
            entsize: 0,
        },
        SectionHeader {
            name: runtime_name,
            sh_type: 1,
            flags: 0x3,
            addr: RUNTIME_BASE,
            offset: runtime_offset as u64,
            size: RUNTIME_GLOBALS_SIZE,
            link: 0,
            info: 0,
            align: 8,
            entsize: 0,
        },
        SectionHeader {
            name: heap_name,
            sh_type: 8,
            flags: 0x3,
            addr: RUNTIME_BASE + RUNTIME_GLOBALS_SIZE,
            offset: runtime_offset as u64 + RUNTIME_GLOBALS_SIZE,
            size: HEAP_SIZE,
            link: 0,
            info: 0,
            align: 16,
            entsize: 0,
        },
        SectionHeader {
            name: symtab_name,
            sh_type: 2,
            flags: 0,
            addr: 0,
            offset: symtab_offset as u64,
            size: symtab.len() as u64,
            link: strtab_section_index,
            info: 1,
            align: 8,
            entsize: 24,
        },
        SectionHeader {
            name: strtab_name,
            sh_type: 3,
            flags: 0,
            addr: 0,
            offset: strtab_offset as u64,
            size: strtab.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_info_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_info_offset as u64,
            size: debug.info.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_abbrev_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_abbrev_offset as u64,
            size: debug.abbrev.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_line_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_line_offset as u64,
            size: debug.line.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_line_str_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_line_str_offset as u64,
            size: debug.line_str.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_str_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_str_offset as u64,
            size: debug.str.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: shstrtab_name,
            sh_type: 3,
            flags: 0,
            addr: 0,
            offset: shstrtab_offset as u64,
            size: shstrtab.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
    ];
    output.resize(shoff + headers.len() * 64, 0);
    write_section_headers(&mut output, shoff, &headers);
    write_elf_header(
        &mut output,
        start_address,
        &segments,
        shoff as u64,
        headers.len() as u16,
        shstrtab_section_index,
        target.machine(),
    );
    Ok(output)
}

#[derive(Clone, Copy, Debug)]
struct SectionHeader {
    name: u32,
    sh_type: u32,
    flags: u64,
    addr: u64,
    offset: u64,
    size: u64,
    link: u32,
    info: u32,
    align: u64,
    entsize: u64,
}

fn add_section_name(table: &mut Vec<u8>, name: &str) -> u32 {
    let offset = table.len() as u32;
    table.extend_from_slice(name.as_bytes());
    table.push(0);
    offset
}

fn write_section_headers(output: &mut [u8], shoff: usize, headers: &[SectionHeader]) {
    for (index, header) in headers.iter().enumerate() {
        let base = shoff + index * 64;
        output[base..base + 4].copy_from_slice(&header.name.to_le_bytes());
        output[base + 4..base + 8].copy_from_slice(&header.sh_type.to_le_bytes());
        output[base + 8..base + 16].copy_from_slice(&header.flags.to_le_bytes());
        output[base + 16..base + 24].copy_from_slice(&header.addr.to_le_bytes());
        output[base + 24..base + 32].copy_from_slice(&header.offset.to_le_bytes());
        output[base + 32..base + 40].copy_from_slice(&header.size.to_le_bytes());
        output[base + 40..base + 44].copy_from_slice(&header.link.to_le_bytes());
        output[base + 44..base + 48].copy_from_slice(&header.info.to_le_bytes());
        output[base + 48..base + 56].copy_from_slice(&header.align.to_le_bytes());
        output[base + 56..base + 64].copy_from_slice(&header.entsize.to_le_bytes());
    }
}

#[derive(Clone, Copy, Debug)]
struct ProgramSegment {
    offset: u64,
    vaddr: u64,
    file_size: u64,
    mem_size: u64,
    flags: u32,
}

fn resolve_symbol(
    index: SymbolIndex,
    symbols: &HashMap<SymbolIndex, u64>,
    names: &HashMap<SymbolIndex, String>,
    externals: &HashMap<String, u64>,
) -> Result<u64, CodegenError> {
    if let Some(address) = symbols.get(&index) {
        return Ok(*address);
    }
    if let Some(name) = names.get(&index) {
        if let Some(address) = externals.get(name) {
            return Ok(*address);
        }
        return Err(CodegenError::new(format!(
            "failed to resolve external symbol `{name}`"
        )));
    }
    Err(CodegenError::new("relocation to an unknown symbol"))
}

fn apply_relocation(
    data: &mut [u8],
    offset: usize,
    relocation: &object::Relocation,
    target: Target,
    symbol: u64,
    place: u64,
) -> Result<(), CodegenError> {
    let implicit = if relocation.has_implicit_addend() {
        read_implicit_addend(data, offset, relocation.size())?
    } else {
        0
    };
    let addend = relocation.addend() + implicit;
    if target == Target::Aarch64 {
        return apply_relocation_aarch64(data, offset, relocation, symbol, place, addend);
    }
    let value = match relocation.kind() {
        RelocationKind::Relative | RelocationKind::PltRelative => {
            (symbol as i64).wrapping_add(addend) - place as i64
        }
        RelocationKind::Absolute => (symbol as i64).wrapping_add(addend),
        other => {
            return Err(CodegenError::new(format!(
                "unsupported relocation {other:?}"
            )));
        }
    };
    match relocation.size() {
        32 => {
            let value = i32::try_from(value)
                .map_err(|_| CodegenError::new("32-bit relocation does not fit in range"))?;
            if offset + 4 > data.len() {
                return Err(CodegenError::new("relocation past the end of the section"));
            }
            data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        64 => {
            if offset + 8 > data.len() {
                return Err(CodegenError::new("relocation past the end of the section"));
            }
            data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        size => {
            return Err(CodegenError::new(format!(
                "unsupported relocation size {size}"
            )));
        }
    }
    Ok(())
}

fn apply_relocation_aarch64(
    data: &mut [u8],
    offset: usize,
    relocation: &object::Relocation,
    symbol: u64,
    place: u64,
    addend: i64,
) -> Result<(), CodegenError> {
    let r_type = match relocation.flags() {
        object::RelocationFlags::Elf { r_type } => r_type,
        other => {
            return Err(CodegenError::new(format!(
                "AArch64: unsupported flags {other:?}"
            )));
        }
    };
    let value = symbol as i64 + addend;
    match r_type {
        // R_AARCH64_ABS64
        257 => write_u64(data, offset, value)?,
        // R_AARCH64_CALL26 / R_AARCH64_JUMP26
        282 | 283 => {
            let delta = (value - place as i64) >> 2;
            if !(-(1i64 << 25)..(1i64 << 25)).contains(&delta) {
                return Err(CodegenError::new("AArch64 branch out of range"));
            }
            let mut word = read_u32(data, offset)?;
            word = (word & !0x03ff_ffff) | (delta as u32 & 0x03ff_ffff);
            write_u32(data, offset, word)?;
        }
        // R_AARCH64_ADR_PREL_PG_HI21
        275 => {
            let target_page = value & !0xfff;
            let place_page = (place & !0xfff) as i64;
            let delta = (target_page - place_page) >> 12;
            if !(-(1i64 << 20)..(1i64 << 20)).contains(&delta) {
                return Err(CodegenError::new("AArch64 ADRP out of range"));
            }
            let delta = delta as u32;
            let mut word = read_u32(data, offset)?;
            word &= !((0x3u32 << 29) | (0x7ffffu32 << 5));
            word |= (delta & 0x3) << 29;
            word |= ((delta >> 2) & 0x7ffff) << 5;
            write_u32(data, offset, word)?;
        }
        // R_AARCH64_ADD_ABS_LO12_NC
        277 => {
            let mut word = read_u32(data, offset)?;
            word &= !(0xfffu32 << 10);
            word |= ((value as u64 & 0xfff) as u32) << 10;
            write_u32(data, offset, word)?;
        }
        // R_AARCH64_LDST64_ABS_LO12_NC
        285 => {
            let mut word = read_u32(data, offset)?;
            word &= !(0xfffu32 << 10);
            word |= (((value as u64 & 0xfff) >> 3) as u32) << 10;
            write_u32(data, offset, word)?;
        }
        // R_AARCH64_LDST128_ABS_LO12_NC
        286 => {
            let mut word = read_u32(data, offset)?;
            word &= !(0xfffu32 << 10);
            word |= (((value as u64 & 0xfff) >> 4) as u32) << 10;
            write_u32(data, offset, word)?;
        }
        other => {
            return Err(CodegenError::new(format!(
                "AArch64: unsupported relocation R_AARCH64_{other}"
            )));
        }
    }
    Ok(())
}

fn read_u32(data: &[u8], offset: usize) -> Result<u32, CodegenError> {
    let bytes: [u8; 4] = data
        .get(offset..offset + 4)
        .ok_or_else(|| CodegenError::new("relocation past the end of the section"))?
        .try_into()
        .expect("slice length");
    Ok(u32::from_le_bytes(bytes))
}

fn write_u32(data: &mut [u8], offset: usize, value: u32) -> Result<(), CodegenError> {
    if offset + 4 > data.len() {
        return Err(CodegenError::new("relocation past the end of the section"));
    }
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn write_u64(data: &mut [u8], offset: usize, value: i64) -> Result<(), CodegenError> {
    if offset + 8 > data.len() {
        return Err(CodegenError::new("relocation past the end of the section"));
    }
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn read_implicit_addend(data: &[u8], offset: usize, size: u8) -> Result<i64, CodegenError> {
    match size {
        32 => {
            let bytes: [u8; 4] = data
                .get(offset..offset + 4)
                .ok_or_else(|| CodegenError::new("addend past the end of the section"))?
                .try_into()
                .expect("slice length");
            Ok(i64::from(i32::from_le_bytes(bytes)))
        }
        64 => {
            let bytes: [u8; 8] = data
                .get(offset..offset + 8)
                .ok_or_else(|| CodegenError::new("addend past the end of the section"))?
                .try_into()
                .expect("slice length");
            Ok(i64::from_le_bytes(bytes))
        }
        _ => Err(CodegenError::new("unknown addend size")),
    }
}

fn align_output(output: &mut Vec<u8>, align: u64) -> usize {
    let align = align.max(1) as usize;
    let remainder = output.len() % align;
    if remainder != 0 {
        output.resize(output.len() + (align - remainder), 0);
    }
    output.len()
}

fn write_elf_header(
    output: &mut [u8],
    entry: u64,
    segments: &[ProgramSegment],
    shoff: u64,
    shnum: u16,
    shstrndx: u16,
    machine: u16,
) {
    output[0..4].copy_from_slice(b"\x7fELF");
    output[4] = 2; // ELFCLASS64
    output[5] = 1; // ELFDATA2LSB
    output[6] = 1; // EV_CURRENT
    output[7] = 0; // System V ABI
    // e_type = ET_EXEC
    output[16..18].copy_from_slice(&2u16.to_le_bytes());
    // e_machine
    output[18..20].copy_from_slice(&machine.to_le_bytes());
    // e_version
    output[20..24].copy_from_slice(&1u32.to_le_bytes());
    // e_entry
    output[24..32].copy_from_slice(&entry.to_le_bytes());
    // e_phoff
    output[32..40].copy_from_slice(&64u64.to_le_bytes());
    // e_shoff
    output[40..48].copy_from_slice(&shoff.to_le_bytes());
    // e_flags = 0
    // e_ehsize
    output[52..54].copy_from_slice(&64u16.to_le_bytes());
    // e_phentsize
    output[54..56].copy_from_slice(&56u16.to_le_bytes());
    // e_phnum
    output[56..58].copy_from_slice(&(segments.len() as u16).to_le_bytes());
    // e_shentsize
    output[58..60].copy_from_slice(&64u16.to_le_bytes());
    // e_shnum
    output[60..62].copy_from_slice(&shnum.to_le_bytes());
    // e_shstrndx
    output[62..64].copy_from_slice(&shstrndx.to_le_bytes());

    for (index, segment) in segments.iter().enumerate() {
        let ph = 64 + index * 56;
        // p_type = PT_LOAD
        output[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes());
        // p_flags
        output[ph + 4..ph + 8].copy_from_slice(&segment.flags.to_le_bytes());
        // p_offset
        output[ph + 8..ph + 16].copy_from_slice(&segment.offset.to_le_bytes());
        // p_vaddr
        output[ph + 16..ph + 24].copy_from_slice(&segment.vaddr.to_le_bytes());
        // p_paddr
        output[ph + 24..ph + 32].copy_from_slice(&segment.vaddr.to_le_bytes());
        // p_filesz
        output[ph + 32..ph + 40].copy_from_slice(&segment.file_size.to_le_bytes());
        // p_memsz
        output[ph + 40..ph + 48].copy_from_slice(&segment.mem_size.to_le_bytes());
        // p_align
        output[ph + 48..ph + 56].copy_from_slice(&0x1000u64.to_le_bytes());
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn compile_src(source: &str) -> Vec<u8> {
        compile_src_with(source, Target::host())
    }

    fn compile_src_with(source: &str, target: Target) -> Vec<u8> {
        let program = pl_parser::parse_source(source).expect("parse");
        let module = pl_ir::lower(&program).expect("lower");
        compile_with(
            &module,
            Options {
                optimize: false,
                target,
                ..Options::default()
            },
        )
        .expect("compile")
    }

    fn compile_src_with_trace_names(
        source: &str,
        target: Target,
        names: &[(&str, &str)],
    ) -> Vec<u8> {
        let program = pl_parser::parse_source(source).expect("parse");
        let module = pl_ir::lower(&program).expect("lower");
        let trace_names = names
            .iter()
            .map(|(name, display)| (name.to_string(), display.to_string()))
            .collect();
        compile_with(
            &module,
            Options {
                optimize: false,
                target,
                trace_names,
                ..Options::default()
            },
        )
        .expect("compile")
    }

    fn program_headers(elf: &[u8]) -> Vec<(u32, u64, u64)> {
        let phoff = u64::from_le_bytes(elf[32..40].try_into().unwrap()) as usize;
        let phnum = u16::from_le_bytes(elf[56..58].try_into().unwrap()) as usize;
        (0..phnum)
            .map(|index| {
                let ph = phoff + index * 56;
                let flags = u32::from_le_bytes(elf[ph + 4..ph + 8].try_into().unwrap());
                let offset = u64::from_le_bytes(elf[ph + 8..ph + 16].try_into().unwrap());
                let file_size = u64::from_le_bytes(elf[ph + 32..ph + 40].try_into().unwrap());
                (flags, offset, file_size)
            })
            .collect()
    }

    fn run_command(mut command: Command) -> Output {
        for _ in 0..50 {
            match command.output() {
                Ok(output) => return output,
                Err(error) if error.raw_os_error() == Some(26) => {
                    // ETXTBSY: a parallel test still has the file open.
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("run native binary: {error}"),
            }
        }
        panic!("run native binary: Text file busy");
    }

    /// Command that runs a binary built for `target` on this host.
    ///
    /// The host target runs directly; a cross target needs an emulator, and the
    /// caller skips the test when there is none. Hard-coding one target used to
    /// make these tests pass by doing nothing on the other architecture.
    fn runner(target: Target, path: &std::path::Path) -> Option<Command> {
        if target == Target::host() {
            return Some(Command::new(path));
        }
        let emulator = match target {
            Target::X86_64 => "qemu-x86_64-static",
            Target::Aarch64 => "qemu-aarch64-static",
        };
        if Command::new(emulator).arg("--version").output().is_err() {
            return None;
        }
        let mut command = Command::new(emulator);
        command.arg(path);
        Some(command)
    }

    fn run_elf(bytes: &[u8]) -> Output {
        let path = std::env::temp_dir().join(format!(
            "pl_native_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, bytes).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let output = run_command(Command::new(&path));
        let _ = std::fs::remove_file(path);
        output
    }

    #[test]
    fn emits_dwarf_line_info() {
        let program =
            pl_parser::parse_source("fn main() {\n  println(\"debug\")\n}\n").expect("parse");
        let module = pl_ir::lower(&program).expect("lower");
        let elf = compile_with(
            &module,
            Options {
                debug_functions: vec![DebugFunction {
                    name: "main".into(),
                    file: "demo.kn".into(),
                    line: 1,
                    column: 1,
                }],
                target: Target::host(),
                ..Options::default()
            },
        )
        .expect("compile");
        let file = object::File::parse(&*elf).expect("valid ELF");
        let sizes: HashMap<&str, u64> = file
            .sections()
            .filter_map(|section| section.name().ok().map(|name| (name, section.size())))
            .collect();
        assert!(sizes.get(".debug_info").copied().unwrap_or(0) > 0);
        assert!(sizes.get(".debug_abbrev").copied().unwrap_or(0) > 0);
        assert!(sizes.get(".debug_line").copied().unwrap_or(0) > 0);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "debug\n");
    }

    #[test]
    fn runs_native_hello() {
        let elf = compile_src("fn main() {\n  println(\"hello, native skein\")\n}");
        let file = object::File::parse(&*elf).expect("valid ELF");
        assert_eq!(file.entry(), 0x401000);
        let headers = program_headers(&elf);
        assert_eq!(headers.len(), 3);
        assert_eq!(headers[0].0, 5, "text: R|X");
        assert_eq!(headers[1].0, 6, "data: R|W");
        assert_eq!(headers[2].0, 6, "runtime/heap: R|W");
        assert!(headers[1].2 > 0);
        assert!(headers.iter().all(|(flags, _, _)| flags & 7 != 7));
        let sections: Vec<&str> = file.sections().filter_map(|s| s.name().ok()).collect();
        assert!(sections.contains(&".text"));
        assert!(sections.contains(&".data"));
        assert!(sections.contains(&".runtime"));
        assert!(sections.contains(&".heap"));
        assert!(sections.contains(&".symtab"));
        assert!(sections.contains(&".strtab"));
        let symbols: Vec<&str> = file.symbols().filter_map(|s| s.name().ok()).collect();
        assert!(symbols.contains(&"main"));
        assert!(symbols.contains(&"__pl_entry"));
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "hello, native skein\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_arithmetic_and_exit_code() {
        let elf = compile_src(
            "fn add(a: Int, b: Int) -> Int { a + b }\n\
             fn main() -> Int {\n\
             \x20 println(add(2, 3))\n\
             \x20 (2 + 3) * 7 - 1\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "5\n");
        assert_eq!(output.status.code(), Some(34));
    }

    #[test]
    fn runs_native_recursion_and_negative_int() {
        let elf = compile_src(
            "fn factorial(n: Int) -> Int {\n\
             \x20 if n <= 1 { 1 } else { n * factorial(n - 1) }\n\
             \x20 }\n\
             fn main() -> Int {\n\
             \x20 println(factorial(5))\n\
             \x20 println(-42)\n\
             \x20 0\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "120\n-42\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_strings() {
        let elf = compile_src(
            "fn main() -> Int {\n\
             \x20 let a = \"hello\"\n\
             \x20 let b = \" world\"\n\
             \x20 let c = a + b\n\
             \x20 println(c)\n\
             \x20 let d = \"hello\" + \" world\"\n\
             \x20 println(len(d))\n\
             \x20 println(\"hello\" == \"hello\")\n\
             \x20 println(\"hello\" != \"world\")\n\
             \x20 0\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "hello world\n11\ntrue\ntrue\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_lists() {
        let elf = compile_src(
            "fn sum(xs: [Int]) -> Int {\n\
             \x20 let total = 0\n\
             \x20 for x in xs { total := total + x }\n\
             \x20 total\n\
             \x20 }\n\
             fn main() -> Int {\n\
             \x20 println(sum([1, 2, 3, 4]))\n\
             \x20 let xs = [10, 20, 30]\n\
             \x20 println(xs[1])\n\
             \x20 let ys = [10, 20, 30]\n\
             \x20 println(len(ys))\n\
             \x20 let zs = [1, 2] + [3, 4]\n\
             \x20 println(len(zs))\n\
             \x20 let names = [\"Ada\", \"Bob\"]\n\
             \x20 for name in names { println(name) }\n\
             \x20 let flags = [true, false]\n\
             \x20 for flag in flags { println(flag) }\n\
             \x20 0\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "10\n20\n3\n4\nAda\nBob\ntrue\nfalse\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_records() {
        let elf = compile_src(
            "fn name_of(user: %{name: Str, age: Int}) -> Str {\n\
             \x20 user.name\n\
             \x20 }\n\
             fn make_user() -> %{name: Str, age: Int} {\n\
             \x20 %{name: \"Ada\", age: 42}\n\
             \x20 }\n\
             fn is_ok(flags: %{ok: Bool}) -> Bool { flags.ok }\n\
             fn main() -> Int {\n\
             \x20 println(name_of(%{name: \"Bob\", age: 30}))\n\
             \x20 let user = make_user()\n\
             \x20 println(user.name)\n\
             \x20 println(is_ok(%{ok: true}))\n\
             \x20 0\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "Bob\nAda\ntrue\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_adt_and_match() {
        let elf = compile_src(
            "type Maybe = Nothing | Just(Int)\n\
             type Shape = Circle(Int) | Rect(Int, Int)\n\
             fn unwrap(value: Maybe, fallback: Int) -> Int {\n\
             \x20 match value {\n\
             \x20   Nothing => fallback\n\
             \x20   Just(x) => x\n\
             \x20 }\n\
             \x20 }\n\
             fn area(shape: Shape) -> Int {\n\
             \x20 match shape {\n\
             \x20   Circle(r) => 3 * r * r\n\
             \x20   Rect(w, h) => w * h\n\
             \x20 }\n\
             \x20 }\n\
             fn sign(n: Int) -> Int {\n\
             \x20 match n {\n\
             \x20   x if x > 0 => 1\n\
             \x20   0 => 0\n\
             \x20   _ => -1\n\
             \x20 }\n\
             \x20 }\n\
             fn record_name(user: %{name: Str, age: Int}) -> Str {\n\
             \x20 match user { %{name} => name }\n\
             \x20 }\n\
             fn main() -> Int {\n\
             \x20 println(unwrap(Just(42), 0))\n\
             \x20 println(unwrap(Nothing, 7))\n\
             \x20 println(area(Circle(2)))\n\
             \x20 println(area(Rect(3, 4)))\n\
             \x20 println(sign(10))\n\
             \x20 println(sign(-5))\n\
             \x20 println(record_name(%{name: \"Ada\", age: 42}))\n\
             \x20 0\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "42\n7\n12\n12\n1\n-1\nAda\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_args_and_panic() {
        let args_elf = compile_src(
            "fn main(args: [Str]) -> Int {\n\
             \x20 for arg in args { println(arg) }\n\
             \x20 0\n\
             \x20 }",
        );
        let path = std::env::temp_dir().join(format!(
            "pl_native_args_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, &args_elf).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let mut command = Command::new(&path);
        command.args(["one", "two three"]);
        let output = run_command(command);
        let _ = std::fs::remove_file(path);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "one\ntwo three\n");
        assert_eq!(output.status.code(), Some(0));

        let panic_elf = compile_src(
            "fn main() {\n\
             \x20 println(\"before\")\n\
             \x20 panic(\"boom\")\n\
             \x20 }",
        );
        let output = run_elf(&panic_elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "before\n");
        assert!(String::from_utf8_lossy(&output.stderr).contains("boom"));
        assert_eq!(output.status.code(), Some(101));
    }

    #[test]
    fn runs_native_panic_backtrace() {
        let elf = compile_src(
            "fn inner() -> Int {\n\
             \x20 panic(\"boom\")\n\
             }\n\
             fn middle() -> Int {\n\
             \x20 inner()\n\
             }\n\
             fn main() {\n\
             \x20 println(middle())\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "boom\ninner\nmiddle\nmain\n"
        );
        assert_eq!(output.status.code(), Some(101));
    }

    #[test]
    fn runs_native_panic_backtrace_with_source_names() {
        let elf = compile_src_with_trace_names(
            "fn inner() -> Int {\n\
             \x20 panic(\"boom\")\n\
             }\n\
             fn main() {\n\
             \x20 println(inner())\n\
             }",
            Target::host(),
            &[
                ("inner", "inner (demo.kn:1:1)"),
                ("main", "main (demo.kn:4:1)"),
            ],
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "boom\ninner (demo.kn:1:1)\nmain (demo.kn:4:1)\n"
        );
        assert_eq!(output.status.code(), Some(101));
    }

    #[test]
    fn runs_native_float_and_containers() {
        let elf = compile_src(
            "type Boxed = Box(Float) | Empty\n\
             fn scale(x: Float, k: Float) -> Float { x * k }\n\
             fn absf(x: Float) -> Float { if x < 0.0 { -x } else { x } }\n\
             fn main() {\n\
             \x20 let x = 2.5\n\
             \x20 let y = scale(x, 2.0)\n\
             \x20 println(y)\n\
             \x20 println(absf(-3.25))\n\
             \x20 println(x < y)\n\
             \x20 let xs = [1.5, 2.5]\n\
             \x20 for item in xs { println(item) }\n\
             \x20 let b = Box(3.5)\n\
             \x20 match b { Box(v) => println(v), Empty => println(0.0) }\n\
             \x20 let r = %{value: 4.25}\n\
             \x20 println(r.value)\n\
             \x20 println(\"interp = {x}/\" + \"{y}\")\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "5\n3.25\ntrue\n1.5\n2.5\n3.5\n4.25\ninterp = 2.5/5\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_float_aarch64_when_qemu_is_available() {
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let elf = compile_src_with(
            "fn scale(x: Float, k: Float) -> Float { x * k }\n\
             fn absf(x: Float) -> Float { if x < 0.0 { -x } else { x } }\n\
             fn main() {\n\
             \x20 println(scale(1.5, 2.0))\n\
             \x20 println(absf(-3.25))\n\
             \x20 let x = 1.25\n\
             \x20 println(\"x = {x}\")\n\
             }",
            Target::Aarch64,
        );
        let path = std::env::temp_dir().join(format!(
            "pl_native_arm_float_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, &elf).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let mut command = Command::new("qemu-aarch64-static");
        command.arg(&path);
        let output = run_command(command);
        let _ = std::fs::remove_file(path);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "3\n3.25\nx = 1.25\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_nested_adt_and_records() {
        let elf = compile_src(
            "type Inner = Val(Int) | Empty\n\
             type Outer = Wrap(Inner) | Blank\n\
             fn main() {\n\
             \x20 let x = Wrap(Val(7))\n\
             \x20 match x { Wrap(Val(n)) => println(n), _ => println(0) }\n\
             \x20 let xs = [Val(1), Val(2)]\n\
             \x20 for item in xs {\n\
             \x20   match item { Val(n) => println(n), Empty => println(0) }\n\
             \x20 }\n\
             \x20 let rec = %{inner: %{value: 9}}\n\
             \x20 println(rec.inner.value)\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "7\n1\n2\n9\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_char() {
        let elf = compile_src(
            "fn classify(ch: Char) -> Str {\n\
             \x20 match ch {\n\
             \x20   'a' | 'b' => \"ab\"\n\
             \x20   _ => \"other\"\n\
             \x20 }\n\
             }\n\
             fn main() {\n\
             \x20 println('A')\n\
             \x20 println('é')\n\
             \x20 println(classify('a'))\n\
             \x20 for ch in ['x', 'y'] { println(ch) }\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "A\né\nab\nx\ny\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_list_and_or_patterns() {
        let elf = compile_src(
            "fn sum(xs: [Int]) -> Int {\n\
             \x20 match xs {\n\
             \x20   [] => 0\n\
             \x20   [x, ..rest] => x + sum(rest)\n\
             \x20 }\n\
             }\n\
             fn small(n: Int) -> Bool {\n\
             \x20 match n {\n\
             \x20   0 | 1 => true\n\
             \x20   _ => false\n\
             \x20 }\n\
             }\n\
             fn pair_sum(xs: [Int]) -> Int {\n\
             \x20 match xs {\n\
             \x20   [a, b] => a + b\n\
             \x20   _ => -1\n\
             \x20 }\n\
             }\n\
             fn main() {\n\
             \x20 println(sum([1, 2, 3]))\n\
             \x20 println(small(1))\n\
             \x20 println(small(2))\n\
             \x20 println(pair_sum([1]))\n\
             \x20 println(pair_sum([1, 2]))\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "6\ntrue\nfalse\n-1\n3\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_empty_list_annotations() {
        let elf = compile_src(
            "fn sum(xs: [Int]) -> Int {\n\
             \x20 match xs {\n\
             \x20   [] => 0\n\
             \x20   [x, ..rest] => x + sum(rest)\n\
             \x20 }\n\
             }\n\
             fn empty() -> [Int] { [] }\n\
             fn main() {\n\
             \x20 let empty: [Int] = []\n\
             \x20 println(sum(empty))\n\
             \x20 println(sum([]))\n\
             \x20 println(len(empty()))\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "0\n0\n0\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn guards_uncatchable_signals_and_unbounded_ranges() {
        // The interpreter refuses both; the native backend used to hand them
        // straight to the runtime stub, so the same program could freeze or kill
        // the process instead of reporting an error.
        for (source, expected) in [
            (
                "fn main() { os_raise(9) }",
                "os_raise refuses an uncatchable signal",
            ),
            (
                "fn main() { os_raise(19) }",
                "os_raise refuses an uncatchable signal",
            ),
            (
                "fn main() { os_raise(0) }",
                "os_raise refuses an uncatchable signal",
            ),
            (
                "fn main() { println(len(range(0, 2000000))) }",
                "range limit exceeded",
            ),
        ] {
            let elf = compile_src(source);
            let output = run_elf(&elf);
            assert_eq!(output.status.code(), Some(101), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(expected), "{source}: {stderr}");
        }

        // The allowed paths keep working: a small range, and a catchable signal
        // number that is never actually raised.
        let elf = compile_src("fn main() {\n  println(len(range(0, 3)))\n}");
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "3\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn reports_heap_exhaustion_when_reading_a_large_file() {
        // `pl_read_file` stats the file and refuses before allocating, but the
        // refusal path used to exit 1 without a word. The heap is 16 MiB, so a
        // 17 MiB file is enough to reach it.
        let path = std::env::temp_dir().join(format!("pl_native_big_{}.bin", std::process::id()));
        let file = std::fs::File::create(&path).expect("create");
        // Sparse: lseek(SEEK_END) reports the size without writing the bytes.
        file.set_len(HEAP_SIZE + 1).expect("set len");
        drop(file);
        let source = format!(
            "fn main() {{\n  let data = read_file_bytes(\"{}\")\n  println(bytes_len(&data))\n}}",
            path.display()
        );
        let elf = compile_src(&source);
        let output = run_elf(&elf);
        let _ = std::fs::remove_file(&path);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("out of memory"),
            "expected a diagnostic, got {stderr:?}"
        );
    }

    #[test]
    fn runs_native_checked_arithmetic() {
        for (source, expected) in [
            (
                "fn main() { println(9223372036854775807 + 1) }",
                "integer overflow",
            ),
            ("fn main() { println(10 / 0) }", "division by zero"),
            ("fn main() { println(1 << 64) }", "shift out of range"),
        ] {
            let elf = compile_src(source);
            let output = run_elf(&elf);
            assert_eq!(output.status.code(), Some(101), "{source}");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(expected),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn runs_native_format_specs() {
        let elf = compile_src(
            "fn main() {\n\
             \x20 let n = 255\n\
             \x20 let neg = -42\n\
             \x20 println(\"hex = {n:08x}\")\n\
             \x20 println(\"HEX = {n:X}\")\n\
             \x20 println(\"bin = {n:08b}\")\n\
             \x20 println(\"oct = {n:o}\")\n\
             \x20 println(\"dec = {neg:08}\")\n\
             \x20 println(\"plain = {n}\")\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "hex = 000000ff\nHEX = FF\nbin = 11111111\noct = 377\ndec = -0000042\nplain = 255\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_bytes() {
        let elf = compile_src(
            "fn main() {\n\
             \x20 println(b\"hi\\xff\")\n\
             \x20 println(bytes_len(&b\"hi\\xff\"))\n\
             \x20 println(b\"hi\\xff\"[0])\n\
             \x20 println(bytes_slice(&b\"hi\\xff\", 1, 3))\n\
             \x20 println(bytes_concat(&b\"ab\", &b\"cd\"))\n\
             \x20 println(bytes_patch(&b\"abc\", 1, b\"XY\"))\n\
             \x20 println(b\"aa\" == b\"aa\")\n\
             \x20 println(b\"a\" != b\"b\")\n\
             \x20 println(str_bytes(\"ok\"))\n\
             \x20 println(bytes_to_str(&b\"ok\"))\n\
             \x20 let z = b\"hi\\xff\"\n\
             \x20 println(\"z = {z}\")\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "b\"hi\\xff\"\n3\n104\nb\"i\\xff\"\nb\"abcd\"\nb\"aXY\"\ntrue\ntrue\nb\"ok\"\nok\nz = b\"hi\\xff\"\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_bytes_aarch64_when_qemu_is_available() {
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let elf = compile_src_with(
            "fn main() {\n\
             \x20 println(b\"hi\\xff\")\n\
             \x20 println(bytes_slice(&b\"hi\\xff\", 1, 3))\n\
             \x20 println(bytes_patch(&b\"abc\", 1, b\"XY\"))\n\
             \x20 println(bytes_to_str(&b\"ok\"))\n\
             }",
            Target::Aarch64,
        );
        let path = std::env::temp_dir().join(format!(
            "pl_native_arm_bytes_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, &elf).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let mut command = Command::new("qemu-aarch64-static");
        command.arg(&path);
        let output = run_command(command);
        let _ = std::fs::remove_file(path);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "b\"hi\\xff\"\nb\"i\\xff\"\nb\"aXY\"\nok\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_file_io() {
        let text_path = std::env::temp_dir().join(format!(
            "pl_native_fs_{}_{}.txt",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let bytes_path = std::env::temp_dir().join(format!(
            "pl_native_fs_{}_{}.bin",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let missing = std::env::temp_dir().join(format!(
            "pl_native_fs_missing_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let source = format!(
            "fn main() {{\n\
             \x20 write_file(\"{text}\", \"hello\\n\")\n\
             \x20 println(file_exists(\"{text}\"))\n\
             \x20 println(read_file(\"{text}\"))\n\
             \x20 write_file_bytes(\"{bytes}\", b\"ABC\\x00\\xff\")\n\
             \x20 println(file_exists(\"{bytes}\"))\n\
             \x20 println(read_file_bytes(\"{bytes}\"))\n\
             \x20 println(file_exists(\"{missing}\"))\n\
             }}",
            text = text_path.display(),
            bytes = bytes_path.display(),
            missing = missing.display()
        );
        let elf = compile_src(&source);
        let output = run_elf(&elf);
        let _ = std::fs::remove_file(&text_path);
        let _ = std::fs::remove_file(&bytes_path);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "true\nhello\n\ntrue\nb\"ABC\\x00\\xff\"\nfalse\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_file_io_aarch64_when_qemu_is_available() {
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let text_path = std::env::temp_dir().join(format!(
            "pl_native_fs_arm_{}_{}.txt",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let source = format!(
            "fn main() {{\n\
             \x20 write_file(\"{text}\", \"arm\\n\")\n\
             \x20 println(file_exists(\"{text}\"))\n\
             \x20 println(read_file(\"{text}\"))\n\
             }}",
            text = text_path.display()
        );
        let elf = compile_src_with(&source, Target::Aarch64);
        let path = std::env::temp_dir().join(format!(
            "pl_native_arm_fs_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, &elf).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let mut command = Command::new("qemu-aarch64-static");
        command.arg(&path);
        let output = run_command(command);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(&text_path);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "true\narm\n\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_env_and_signals() {
        let elf = compile_src(
            "fn main() {\n\
             \x20 println(len(os_env(\"PATH\")) > 0)\n\
             \x20 println(os_env(\"SKEIN_NO_SUCH_ENV_VAR_12345\"))\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "true\n\n");
        assert_eq!(output.status.code(), Some(0));

        let elf = compile_src(
            "fn main() {\n\
             \x20 println(\"before\")\n\
             \x20 os_raise(11)\n\
             \x20 println(\"after\")\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "before\n");
        assert!(String::from_utf8_lossy(&output.stderr).contains("fatal signal"));
        assert_eq!(output.status.code(), Some(139));
    }

    #[test]
    fn runs_native_env_and_signals_aarch64_when_qemu_is_available() {
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let elf = compile_src_with(
            "fn main() {\n\
             \x20 println(len(os_env(\"PATH\")) > 0)\n\
             \x20 os_raise(11)\n\
             }",
            Target::Aarch64,
        );
        let path = std::env::temp_dir().join(format!(
            "pl_native_arm_env_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, &elf).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let mut command = Command::new("qemu-aarch64-static");
        command.arg(&path);
        let output = run_command(command);
        let _ = std::fs::remove_file(path);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "true\n");
        assert!(String::from_utf8_lossy(&output.stderr).contains("fatal signal"));
        assert_eq!(output.status.code(), Some(139));
    }

    #[test]
    fn runs_native_async_sequential_and_assert() {
        let source = "async fn twice(x: Int) -> Int { x * 2 }\n\
             fn main() {\n\
             \x20 assert(1 < 2)\n\
             \x20 assert_eq(2 + 2, 4)\n\
             \x20 println(fmt_hex(255))\n\
             \x20 println(fmt_bin(5))\n\
             \x20 let t = spawn { 21 }\n\
             \x20 println(await t)\n\
             \x20 println(await twice(5))\n\
             \x20 let u = spawn {\n\
             \x20   sleep(1)\n\
             \x20   7\n\
             \x20 }\n\
             \x20 println(await u)\n\
             }";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "0xff\n0b101\n21\n10\n7\n"
        );
        assert_eq!(output.status.code(), Some(0));

        let fail = compile_src("fn main() { assert(false) }");
        let output = run_elf(&fail);
        assert_eq!(output.status.code(), Some(101));

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_async_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                "0xff\n0b101\n21\n10\n7\n"
            );
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_text_builtins() {
        let source = "fn main() {\n\
             \x20 println(starts_with(&\"hello\", \"he\"))\n\
             \x20 println(starts_with(&\"hello\", \"lo\"))\n\
             \x20 println(ends_with(&\"hello\", \"lo\"))\n\
             \x20 println(ends_with(&\"hello\", \"he\"))\n\
             \x20 println(trim(&\"  hi \\n\"))\n\
             \x20 println(parse_int(&\"  -42 \"))\n\
             \x20 println(parse_int(&\"+7\"))\n\
             }";
        let expected = "true\nfalse\ntrue\nfalse\nhi\n-42\n7\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_text_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_endian_and_elf_magic() {
        let source = "fn main() {\n\
             \x20 println(elf_is_valid(&b\"\\x7fELF\\x02\\x01\\x01\"))\n\
             \x20 println(elf_is_valid(&b\"not elf\"))\n\
             \x20 println(read_u32_le(&b\"\\x7fELF\", 0))\n\
             \x20 let patched = write_u32_le(&b\"\\x7fELF\", 0, 0x11223344)\n\
             \x20 println(read_u32_le(&patched, 0))\n\
             }";
        let expected = "true\nfalse\n1179403647\n287454020\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_elf_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_elf_sections() {
        let sample = compile_src("fn main() { println(\"elf\") }");
        let sample_path = std::env::temp_dir().join(format!(
            "pl_native_elf_sample_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&sample_path, &sample).expect("write sample");
        let source = format!(
            "fn main() {{\n\
             \x20 let data = read_file_bytes(\"{path}\")\n\
             \x20 println(elf_section_exists(&data, &\".text\"))\n\
             \x20 println(elf_section_offset(&data, &\".text\"))\n\
             \x20 println(elf_section_size(&data, &\".text\"))\n\
             \x20 println(elf_section_addr(&data, &\".text\"))\n\
             \x20 println(elf_section_exists(&data, &\".nope\"))\n\
             }}",
            path = sample_path.display()
        );
        let check = |stdout: &[u8]| {
            let text = String::from_utf8_lossy(stdout);
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines.len(), 5, "{text}");
            assert_eq!(lines[0], "true");
            assert_eq!(lines[1], "4096");
            assert!(lines[2].parse::<u64>().unwrap() > 0, "{text}");
            assert_eq!(lines[3], "4198400");
            assert_eq!(lines[4], "false");
        };
        let elf = compile_src(&source);
        let output = run_elf(&elf);
        check(&output.stdout);
        assert_eq!(output.status.code(), Some(0));

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(&source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_elf_sections_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            check(&output.stdout);
            assert_eq!(output.status.code(), Some(0));
        }
        let _ = std::fs::remove_file(sample_path);
    }

    #[test]
    fn runs_native_text_remainder() {
        let source = "fn main() {\n\
             \x20 println(slice(&\"abcdef\", 1, 4))\n\
             \x20 println(replace(&\"a,b,c\", \",\", \"-\"))\n\
             \x20 println(replace(&\"banana\", \"na\", \"NA\"))\n\
             \x20 println(fmt_fixed(parse_float(&\"2.5\"), 2))\n\
             \x20 println(fmt_fixed(parse_float(&\"-0.125\"), 3))\n\
             \x20 println(fmt_fixed(parse_float(&\"1e3\"), 2))\n\
             \x20 println(fmt_fixed(parse_float(&\"2.567\"), 2))\n\
             \x20 let parts = split(&\"a,b,c\", \",\")\n\
             \x20 for p in parts { println(p) }\n\
             \x20 println(len(split(&\"\", \",\")))\n\
             }";
        let expected = "bcd\na-b-c\nbaNANA\n2.50\n-0.125\n1000.00\n2.57\na\nb\nc\n1\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_text_remainder_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_logic_solve() {
        let source = "rel parent(Str, Str)\n\
             fact parent(\"Alice\", \"Bob\")\n\
             fact parent(\"Bob\", \"Carol\")\n\
             rel ancestor(A: Str, B: Str) {\n\
             \x20 parent(A, B)\n\
             \x20 or (parent(A, M) and ancestor(M, B))\n\
             }\n\
             table ancestor/2\n\
             rel numbered(N: Int, S: Str) {\n\
             \x20 N is 7 and parent(\"Alice\", S)\n\
             }\n\
             table numbered/2\n\
             mod lg {\n\
             \x20 rel q(Int)\n\
             \x20 fact q(1)\n\
             \x20 rel p(X: Int) { q(Y) }\n\
             \x20 table p/1\n\
             }\n\
             fn main() {\n\
             \x20 for sol in solve ancestor(\"Alice\", ?who) { println(sol.who) }\n\
             \x20 for sol in solve numbered(?n, ?s) { println(sol.n); println(sol.s) }\n\
             \x20 println(len(query p(1)))\n\
             \x20 println(len(solve p(2)))\n\
             }";
        let expected = "Bob\nCarol\n7\nBob\n1\n1\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_logic_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_parallel_spawn() {
        let source = "async fn twice(x: Int) -> Int { x * 2 }\n\
             async fn slow() -> Int { sleep(100); 1 }\n\
             fn main() {\n\
             \x20 let t = spawn { 21 }\n\
             \x20 println(await t)\n\
             \x20 let s = spawn { \"hello\" }\n\
             \x20 println(await s)\n\
             \x20 let f = spawn { 2.5 }\n\
             \x20 println(await f)\n\
             \x20 let b = spawn { true }\n\
             \x20 println(await b)\n\
             \x20 println(await twice(5))\n\
             \x20 let a = slow()\n\
             \x20 let c = slow()\n\
             \x20 await a\n\
             \x20 await c\n\
             \x20 println(\"done\")\n\
             }";
        // Compile first: the assertion is about two `slow()` calls running in
        // parallel, and Cranelift's compile time is host dependent noise.
        let elf = compile_src(source);
        let started = std::time::Instant::now();
        let output = run_elf(&elf);
        let elapsed = started.elapsed();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "21\nhello\n2.5\ntrue\n10\ndone\n"
        );
        assert_eq!(output.status.code(), Some(0));
        assert!(
            elapsed < std::time::Duration::from_millis(350),
            "parallel spawn took {elapsed:?}"
        );

        let cancel_source = "fn main() {\n\
             \x20 let t = spawn { sleep(5000); 1 }\n\
             \x20 sleep(50)\n\
             \x20 cancel(t)\n\
             \x20 println(\"cancelled\")\n\
             }";
        let started = std::time::Instant::now();
        let elf = compile_src(cancel_source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "cancelled\n");
        assert_eq!(output.status.code(), Some(0));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "cancel took {:?}",
            started.elapsed()
        );

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_parallel_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                "21\nhello\n2.5\ntrue\n10\ndone\n"
            );
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_structured_spawn() {
        let source = "type Boxed = Box(Int) | Empty\n\
             fn main() {\n\
             \x20 let xs = spawn { [1, 2, 3] }\n\
             \x20 println(len(await xs))\n\
             \x20 let r = spawn { %{name: \"Ada\", age: 36} }\n\
             \x20 println((await r).name)\n\
             \x20 let b = spawn { Box(9) }\n\
             \x20 match await b { Box(v) => println(v), Empty => println(0) }\n\
             \x20 let p = spawn { sleep(100); [1, 2] }\n\
             \x20 let q = spawn { sleep(100); [3, 4] }\n\
             \x20 println(len(await p) + len(await q))\n\
             \x20 let outer = spawn {\n\
             \x20   let inner = spawn { [5, 6] }\n\
             \x20   await inner\n\
             \x20 }\n\
             \x20 println(len(await outer))\n\
             }";
        let expected = "3\nAda\n9\n4\n2\n";
        // Same reason as above: measure the program, not the compiler.
        let elf = compile_src(source);
        let started = std::time::Instant::now();
        let output = run_elf(&elf);
        let elapsed = started.elapsed();
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        assert!(
            elapsed < std::time::Duration::from_millis(350),
            "structured parallel spawn took {elapsed:?}"
        );

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_struct_spawn_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_unicode_text() {
        let source = "fn main() {\n\
             \x20 println(trim(&\"\\u{00a0} hi \\u{3000}\"))\n\
             \x20 let parts = split_whitespace(&\"\\u{00a0}a\\u{3000}b\\u{2028}c \")\n\
             \x20 for p in parts { println(p) }\n\
             }";
        let expected = "hi\na\nb\nc\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_unicode_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_stdlib_pipelines_option_and_tuples() {
        let programs: Vec<(&str, &str)> = vec![
            (
                "fn main() {\n\
                 \x20 println(head([1, 2, 3]))\n\
                 \x20 println(last([1, 2, 3]))\n\
                 \x20 for x in reverse([1, 2, 3]) { println(x) }\n\
                 \x20 for x in take([1, 2, 3], 2) { println(x) }\n\
                 \x20 for x in drop([1, 2, 3], 1) { println(x) }\n\
                 \x20 for x in push([1, 2], 3) { println(x) }\n\
                 \x20 for x in range(2, 5) { println(x) }\n\
                 \x20 println(sum([1, 2, 3]))\n\
                 \x20 println(sum([1.5, 2.5]))\n\
                 \x20 println(odd(3))\n\
                 \x20 println(even(4))\n\
                 \x20 println(int(2.9))\n\
                 \x20 println(float(3))\n\
                 \x20 println(str(42))\n\
                 \x20 println(show(true))\n\
                 \x20 println(min(3, 5))\n\
                 \x20 println(max(2.5, 1.5))\n\
                 \x20 println(abs(-7))\n\
                 \x20 println(abs(-2.5))\n\
                 \x20 println(type_of(1))\n\
                 \x20 for c in chars(&\"é\") { println(c) }\n\
                 \x20 println(join([\"a\", \"b\"], \"-\"))\n\
                 }",
                "1\n3\n3\n2\n1\n1\n2\n2\n3\n1\n2\n3\n2\n3\n4\n6\n4\ntrue\ntrue\n2\n3\n42\ntrue\n3\n2.5\n7\n2.5\nInt\né\na-b\n",
            ),
            (
                "fn main() {\n\
                 \x20 println([1, 2, 3, 4] | where \\odd | map (2 *) | sum)\n\
                 \x20 println([1, 2, 3] | fold(0, \\add))\n\
                 \x20 [10, 20] | each (x -> println(x))\n\
                 }",
                "8\n6\n10\n20\n",
            ),
            (
                "fn find(x: Int) -> Option[Int] {\n\
                 \x20 if x > 0 { Some(x) } else { None }\n\
                 }\n\
                 fn parse(x: Int) -> Result[Int, Str] {\n\
                 \x20 if x > 0 { Ok(x) } else { Err(\"bad\") }\n\
                 }\n\
                 fn twice(x: Int) -> Result[Int, Str] {\n\
                 \x20 let v = parse(x)?\n\
                 \x20 Ok(v * 2)\n\
                 }\n\
                 fn main() {\n\
                 \x20 match find(3) { Some(v) => println(v), None => println(0) }\n\
                 \x20 match find(-1) { Some(v) => println(v), None => println(\"none\") }\n\
                 \x20 match twice(5) { Ok(v) => println(v), Err(e) => println(e) }\n\
                 \x20 match twice(-5) { Ok(v) => println(v), Err(e) => println(e) }\n\
                 }",
                "3\nnone\n10\nbad\n",
            ),
            (
                "fn pair() -> (Int, Str) { (1, \"a\") }\n\
                 fn main() {\n\
                 \x20 let p = pair()\n\
                 \x20 println(p[0])\n\
                 \x20 println(p[1])\n\
                 \x20 match (2, \"b\") { (x, y) => { println(x); println(y) } }\n\
                 }",
                "1\na\n2\nb\n",
            ),
        ];
        for &(source, expected) in &programs {
            let elf = compile_src(source);
            let output = run_elf(&elf);
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                expected,
                "x86 program failed"
            );
            assert_eq!(output.status.code(), Some(0));
        }
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            for &(source, expected) in &programs {
                let elf = compile_src_with(source, Target::Aarch64);
                let path = std::env::temp_dir().join(format!(
                    "pl_native_arm_parity_{}_{}.elf",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                std::fs::write(&path, &elf).expect("write elf");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                        .expect("chmod");
                }
                let mut command = Command::new("qemu-aarch64-static");
                command.arg(&path);
                let output = run_command(command);
                let _ = std::fs::remove_file(path);
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout),
                    expected,
                    "ARM program failed"
                );
                assert_eq!(output.status.code(), Some(0));
            }
        }
    }

    #[test]
    fn runs_native_file_handles() {
        let path = std::env::temp_dir().join(format!(
            "pl_native_handle_{}_{}.txt",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let source = format!(
            "fn main() {{\n\
             \x20 let mut f = create(\"{path}\")\n\
             \x20 write(&mut f, \"one\\ntwo\\n\")\n\
             \x20 seek(&mut f, 0)\n\
             \x20 println(read_line(&mut f))\n\
             \x20 println(read_line(&mut f))\n\
             \x20 seek(&mut f, 0)\n\
             \x20 println(read_bytes(&mut f, 3))\n\
             \x20 seek(&mut f, 0)\n\
             \x20 write(&mut f, \"ONE\")\n\
             \x20 close(f)\n\
             \x20 let mut g = open(\"{path}\")\n\
             \x20 println(read(&g))\n\
             \x20 close(g)\n\
             }}",
            path = path.display()
        );
        let expected = "one\ntwo\none\nONE\ntwo\n\n";
        let elf = compile_src(&source);
        let output = run_elf(&elf);
        let _ = std::fs::remove_file(&path);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(&source, Target::Aarch64);
            let elf_path = std::env::temp_dir().join(format!(
                "pl_native_arm_handle_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&elf_path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&elf_path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&elf_path);
            let output = run_command(command);
            let _ = std::fs::remove_file(elf_path);
            let _ = std::fs::remove_file(&path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_nested_lists() {
        let source = "fn grid() -> [[Int]] { [[1, 2], [3, 4]] }\n\
             fn main() {\n\
             \x20 println(len([[1, 2], [3, 4]]))\n\
             \x20 println(len([[1, 2], [3, 4]][0]))\n\
             \x20 println([[1, 2], [3, 4]][0][1])\n\
             \x20 let g = grid()\n\
             \x20 println(g[1][0])\n\
             \x20 for row in g { for x in row { println(x) } }\n\
             }";
        let expected = "2\n2\n2\n3\n1\n2\n3\n4\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_nested_list_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_generic_adts() {
        let source = "type Box[T] = Box(T)\n\
             type Pair[A, B] = Pair(A, B)\n\
             type Maybe[T] = Nothing | Just(T)\n\
             type Wrap[T] = Wrap(Option[T])\n\
             fn unbox(b: Box[Int]) -> Int { match b { Box(v) => v } }\n\
             fn main() {\n\
             \x20 println(unbox(Box(42)))\n\
             \x20 match Pair(1, \"x\") { Pair(a, s) => println(a) }\n\
             \x20 let m: Maybe[Int] = Just(7)\n\
             \x20 match m { Nothing => println(\"nothing\"), Just(v) => println(v) }\n\
             \x20 let n: Maybe[Int] = Nothing\n\
             \x20 match n { Nothing => println(\"none\"), Just(v) => println(v) }\n\
             \x20 match Wrap(Some(5)) { Wrap(o) => match o { None => println(0), Some(v) => println(v) } }\n\
             }";
        let expected = "42\n1\n7\nnone\n5\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_generic_adt_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_shared_primitives() {
        let source = "fn main() {\n\
             \x20 let m: Mutex[Int] = mutex(0)\n\
             \x20 let t = spawn { mutex_update(m, (x -> x + 1)); 0 }\n\
             \x20 await t\n\
             \x20 mutex_update(m, (x -> x + 1))\n\
             \x20 println(mutex_get(m))\n\
             \x20 let rw: RwLock[Str] = rwlock(\"a\")\n\
             \x20 rw_write(rw, \"b\")\n\
             \x20 println(rw_read(rw))\n\
             \x20 let s: Shared[Str] = shared(\"c\")\n\
             \x20 println(shared_get(s))\n\
             \x20 let mf: Mutex[Float] = mutex(1.5)\n\
             \x20 mutex_update(mf, (x -> x + 0.5))\n\
             \x20 println(mutex_get(mf))\n\
             \x20 let ch: Chan[Int] = chan()\n\
             \x20 let worker = spawn { send(ch, 41); send(ch, 1); 0 }\n\
             \x20 println(recv(ch) + recv(ch) + await worker)\n\
             }";
        let expected = "2\nb\nc\n2\n42\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_shared_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_type_of_shapes() {
        let source = "fn main() {\n\
             \x20 println(type_of([1, 2]))\n\
             \x20 println(type_of([[1], [2]]))\n\
             \x20 println(type_of((1, \"a\")))\n\
             \x20 println(type_of(%{name: \"Ada\"}))\n\
             \x20 println(type_of(Some(1)))\n\
             \x20 println(type_of(mutex(1)))\n\
             }";
        let expected = "List\nList\nTuple\nRecord\nVariant\nMutex\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_type_of_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_print_recursive_generics_and_chan_inference() {
        let source = "type Lst[T] = Nil | Cons(T, Lst[T])\n\
             fn sum(l: Lst[Int]) -> Int {\n\
             \x20 match l { Nil => 0, Cons(x, xs) => x + sum(xs) }\n\
             }\n\
             fn main() {\n\
             \x20 print(\"v=\")\n\
             \x20 print(sum(Cons(1, Cons(2, Nil))))\n\
             \x20 print(\"\\n\")\n\
             \x20 let ch = chan()\n\
             \x20 let t = spawn { send(ch, 7); 0 }\n\
             \x20 print(recv(ch) + await t)\n\
             \x20 print(\"\\n\")\n\
             \x20 println(2.5)\n\
             }";
        let expected = "v=3\n7\n2.5\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_small_parity_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_list_patterns_without_out_of_bounds_deref() {
        let source = "type Token = Star | Num(Int)\n\
             fn first(tokens: [Token]) -> Int {\n\
             \x20 match tokens { [Star, ..rest] => 1, _ => 0 }\n\
             }\n\
             fn main() {\n\
             \x20 println(first([]))\n\
             \x20 println(first([Num(1)]))\n\
             \x20 println(first([Star]))\n\
             }";
        let expected = "0\n0\n1\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_list_pattern_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_shared_strings_across_fork() {
        let source = "fn main() {\n\
             \x20 let m: Mutex[Str] = mutex(\"a\")\n\
             \x20 let t = spawn { sleep(100); println(mutex_get(m)); 0 }\n\
             \x20 let s = \"par\" + \"ent\"\n\
             \x20 mutex_set(m, s)\n\
             \x20 await t\n\
             \x20 let ch: Chan[Str] = chan()\n\
             \x20 let u = spawn { sleep(100); println(recv(ch)); 0 }\n\
             \x20 let x = \"he\" + \"llo\"\n\
             \x20 send(ch, x)\n\
             \x20 await u\n\
             }";
        let expected = "parent\nhello\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_shared_str_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_linear_record_alias() {
        let source = "linear type Ticket = %{ id: u64 }\n\
             fn consume(ticket: Ticket) -> u64 {\n\
             \x20 match ticket { %{id} => id }\n\
             }\n\
             fn main() {\n\
             \x20 let ticket: Ticket = %{id: 7u64}\n\
             \x20 println(consume(ticket))\n\
             }";
        let expected = "7\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_linear_record_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_references_and_mutation() {
        let source = "fn add_one(x: &Int) -> Int { *x + 1 }\n\
             fn main() {\n\
             \x20 let x = 41\n\
             \x20 let r = &x\n\
             \x20 println(add_one(r))\n\
             \x20 let mut y = 1\n\
             \x20 { let m = &mut y; *m := 42 }\n\
             \x20 println(y)\n\
             \x20 let mut user = %{profile: %{name: \"Ada\", age: 1}}\n\
             \x20 let name = &mut user.profile.name\n\
             \x20 let age = &mut user.profile.age\n\
             \x20 *name := \"Bob\"\n\
             \x20 *age := 42\n\
             \x20 println(user.profile.name)\n\
             \x20 println(user.profile.age)\n\
             \x20 let mut xs = [1, 2]\n\
             \x20 let first = &mut xs[0]\n\
             \x20 *first := 10\n\
             \x20 println(xs[0])\n\
             \x20 let text = \"hello\"\n\
             \x20 let c = &text[1]\n\
             \x20 println(*c)\n\
             \x20 let a = 1\n\
             \x20 let b = 2\n\
             \x20 let refs: [&Int] = [&a, &b]\n\
             \x20 println(*refs[0])\n\
             \x20 println(*refs[1])\n\
             \x20 let rec: %{a: &Int, b: &Int} = %{a: &a, b: &b}\n\
             \x20 println(*rec.a)\n\
             \x20 println(*rec.b)\n\
             \x20 println(show(refs))\n\
             }";
        let expected = "42\n42\nBob\n42\n10\ne\n1\n2\n1\n2\n[<ref>, <ref>]\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_refs_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_reference_functions_and_bytes() {
        let source = "fn identity_ref(x: &Int) -> &Int { x }\n\
             fn bytes_len_ref(x: &Bytes) -> Int { bytes_len(x) }\n\
             fn main() {\n\
             \x20 let x = 41\n\
             \x20 let r = identity_ref(&x)\n\
             \x20 println(*r)\n\
             \x20 let data = b\"abc\"\n\
             \x20 println(bytes_len_ref(&data))\n\
             \x20 let s = \"hello\"\n\
             \x20 println(starts_with(&s, \"he\"))\n\
             }";
        let expected = "41\n3\ntrue\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_ref_funcs_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_generics_traits_modules_and_rows() {
        fn exercise(programs: &[(&str, &str)], target: Target) {
            for (source, expected) in programs {
                let elf = compile_src_with(source, target);
                let output = run_elf(&elf);
                assert_eq!(String::from_utf8_lossy(&output.stdout), *expected);
                assert_eq!(output.status.code(), Some(0));
            }
        }

        let programs = [
            (
                "type Color = Red | Green\n\
                 fn identity[T](x: T) -> T { x }\n\
                 fn pair[A, B](a: A, b: B) -> (A, B) { (a, b) }\n\
                 fn max_of[T: Ord](a: T, b: T) -> T { if compare(a, b) > 0 { a } else { b } }\n\
                 fn double[T: Add](x: T) -> T { add(x, x) }\n\
                 fn same[T: Eq](a: T, b: T) -> Bool { eq(a, b) }\n\
                 fn render[T: Show](x: T) -> Str { show(x) }\n\
                 fn empty[T]() -> [T] { [] }\n\
                 fn main() {\n\
                 \x20 println(identity(42))\n\
                 \x20 println(identity(\"hi\"))\n\
                 \x20 println(pair(1, \"x\"))\n\
                 \x20 println(max_of(3, 7))\n\
                 \x20 println(max_of(\"a\", \"b\"))\n\
                 \x20 println(double(21))\n\
                 \x20 println(double(\"ab\"))\n\
                 \x20 println(same(1, 1))\n\
                 \x20 println(same(\"a\", \"b\"))\n\
                 \x20 println(render(123))\n\
                 \x20 println([1, 2, 3])\n\
                 \x20 println(show([1, 2]))\n\
                 \x20 println(show((1, \"x\")))\n\
                 \x20 println(show(Some(3)))\n\
                 \x20 println(show(Red))\n\
                 \x20 let empty_ints: [Int] = empty()\n\
                 \x20 println(len(empty_ints))\n\
                 }",
                "42\nhi\n(1, x)\n7\nb\n42\nabab\ntrue\nfalse\n123\n[1, 2, 3]\n[1, 2]\n(1, x)\nSome(3)\nRed()\n0\n",
            ),
            (
                "trait Describe[T] {\n\
                 \x20 fn describe(x: T) -> Str\n\
                 \x20 fn greet(x: T) -> Str { \"hi \" + describe(x) }\n\
                 }\n\
                 impl Describe[Int] { fn describe(x: Int) -> Str { \"int\" } }\n\
                 impl[T: Describe] Describe[[T]] { fn describe(xs: [T]) -> Str { \"list\" } }\n\
                 fn main() {\n\
                 \x20 println(greet(1))\n\
                 \x20 println(describe([[1], [2]]))\n\
                 }",
                "hi int\nlist\n",
            ),
            (
                "mod shapes {\n\
                 \x20 pub type Shape = Circle(Int) | Square(Int)\n\
                 \x20 pub trait Area[T] { fn area(value: T) -> Int }\n\
                 \x20 pub fn describe(shape: Shape) -> Str {\n\
                 \x20   match shape { Circle(_) => \"circle\", Square(_) => \"square\" }\n\
                 \x20 }\n\
                 }\n\
                 use shapes::*\n\
                 impl Area[Shape] {\n\
                 \x20 fn area(shape: Shape) -> Int {\n\
                 \x20   match shape { Circle(radius) => radius * radius * 3, Square(side) => side * side }\n\
                 \x20 }\n\
                 }\n\
                 fn main() {\n\
                 \x20 println(area(Circle(2)))\n\
                 \x20 println(area(Square(3)))\n\
                 \x20 println(describe(Square(3)))\n\
                 }",
                "12\n9\nsquare\n",
            ),
            (
                "fn name_of[R](person: %{name: Str, ..R}) -> Str { person.name }\n\
                 fn main() {\n\
                 \x20 println(name_of(%{name: \"Ada\", age: 36}))\n\
                 \x20 println(name_of(%{name: \"Bob\"}))\n\
                 }",
                "Ada\nBob\n",
            ),
            (
                "fn sub(a: Int, b: Int) -> Int { a - b }\n\
                 fn main() {\n\
                 \x20 println(1 | 2 | add | 4 | mul)\n\
                 \x20 println(10 | 3 | sub)\n\
                 \x20 println(10 | sub(3))\n\
                 }",
                "12\n7\n7\n",
            ),
        ];
        exercise(&programs, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(&programs, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_task_chunk_reuse_and_shared_aggregates() {
        let source = "fn main() {\n\
             \x20 let ch: Chan[[Int]] = chan()\n\
             \x20 let t = spawn { send(ch, [1, 2]); [3, 4] }\n\
             \x20 let from_child = recv(ch)\n\
             \x20 let result = await t\n\
             \x20 println(len(from_child))\n\
             \x20 println(from_child[0])\n\
             \x20 println(result[0])\n\
             \x20 let m: Mutex[[Str]] = mutex([\"a\"])\n\
             \x20 let u = spawn { mutex_set(m, [\"b\", \"c\"]); 0 }\n\
             \x20 await u\n\
             \x20 let xs = mutex_get(m)\n\
             \x20 println(len(xs))\n\
             \x20 println(xs[1])\n\
             \x20 let mut i = 0\n\
             \x20 while i < 100 {\n\
             \x20   let task = spawn { [i, i + 1] }\n\
             \x20   let v = await task\n\
             \x20   if i == 99 { println(v[1]) }\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             }";
        let expected = "2\n1\n3\n2\nc\n100\n";
        let elf = compile_src(source);
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert_eq!(output.status.code(), Some(0));
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_chunk_reuse_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            let output = run_command(command);
            let _ = std::fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
            assert_eq!(output.status.code(), Some(0));
        }
    }

    #[test]
    fn runs_native_allocator_reuse() {
        fn exercise(programs: &[&str], target: Target) {
            for source in programs {
                let elf = compile_src_with(source, target);
                let output = run_elf(&elf);
                assert_eq!(String::from_utf8_lossy(&output.stdout), "done\n");
                assert_eq!(output.status.code(), Some(0));
            }
        }

        let programs = [
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 4000 {\n\
             \x20   let xs = range(0, 1000)\n\
             \x20   let n = len(xs)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 200000 {\n\
             \x20   let a = \"aaaa\" + \"bbbb\"\n\
             \x20   let b = \"cccccccccccccccc\" + \"dddddddddddddddd\"\n\
             \x20   let xs = [len(a), len(b)]\n\
             \x20   let rec = %{a: a, b: b, xs: xs}\n\
             \x20   let n = rec.xs[0] + rec.xs[1]\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
        ];
        exercise(&programs, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(&programs, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_drop_reclaims_memory() {
        fn exercise(programs: &[&str], target: Target) {
            for source in programs {
                let elf = compile_src_with(source, target);
                let output = run_elf(&elf);
                assert_eq!(String::from_utf8_lossy(&output.stdout), "done\n");
                assert_eq!(output.status.code(), Some(0));
            }
        }
        let programs = [
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let xs = [i, i + 1, i + 2]\n\
             \x20   let s = \"a\" + \"b\"\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 200000 {\n\
             \x20   let x = %{a: [i, i + 1], b: \"x\" + \"y\"}\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let s = \"a\" + \"b\"\n\
             \x20   let n = len(s)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn consume(s: Str) -> Int { len(s) }\n\
             fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let s = \"a\" + \"b\"\n\
             \x20   let n = consume(s)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let s = \"a\" + \"b\"\n\
             \x20   let t = s + \"c\"\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let s = \"42\" + \"\"\n\
             \x20   let n = int(s)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 200000 {\n\
             \x20   let xs = [i, i + 1, i + 2]\n\
             \x20   let ys = xs | map (x -> x + 1)\n\
             \x20   let zs = push(ys, i)\n\
             \x20   let ws = reverse(zs)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let m: Mutex[[Int]] = mutex([0])\n\
             \x20 let ch: Chan[[Int]] = chan()\n\
             \x20 let mut i = 0\n\
             \x20 while i < 200000 {\n\
             \x20   mutex_set(m, [i, i + 1])\n\
             \x20   let xs = mutex_get(m)\n\
             \x20   send(ch, [i, i + 2])\n\
             \x20   let ys = recv(ch)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let s: Shared[[Int]] = shared([i, i + 1])\n\
             \x20   let xs = shared_get(s)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let m: Mutex[[Int]] = mutex([i])\n\
             \x20   mutex_set(m, [i, i + 1])\n\
             \x20   let xs = mutex_get(m)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let ch: Chan[[Int]] = chan()\n\
             \x20   send(ch, [i])\n\
             \x20   let xs = recv(ch)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn use_shared(s: Shared[[Int]]) -> Int {\n\
             \x20 let xs = shared_get(s)\n\
             \x20 len(xs)\n\
             }\n\
             fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let s: Shared[[Int]] = shared([i, i + 1])\n\
             \x20   let n = use_shared(s)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn use_mutex(m: Mutex[[Int]]) -> Int {\n\
             \x20 let xs = mutex_get(m)\n\
             \x20 len(xs)\n\
             }\n\
             fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let m: Mutex[[Int]] = mutex([i])\n\
             \x20   let n = use_mutex(m)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn use_chan(ch: Chan[[Int]]) -> Int {\n\
             \x20 send(ch, [1])\n\
             \x20 let xs = recv(ch)\n\
             \x20 len(xs)\n\
             }\n\
             fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let ch: Chan[[Int]] = chan()\n\
             \x20   let n = use_chan(ch)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 500000 {\n\
             \x20   let s = trim(&(\"  ab  \"))\n\
             \x20   let n = len(s)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn make(n: Int) -> Shared[[Int]] { shared([n]) }\n\
             fn identity(s: Shared[[Int]]) -> Shared[[Int]] { s }\n\
             fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 1000000 {\n\
             \x20   let a = make(i)\n\
             \x20   let xs = shared_get(a)\n\
             \x20   let n = len(xs)\n\
             \x20   let b = identity(a)\n\
             \x20   let ys = shared_get(b)\n\
             \x20   let m = len(ys)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
        ];
        exercise(&programs, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(&programs, Target::Aarch64);
        }
    }

    #[test]
    fn cancels_native_blocking_file_io() {
        use std::time::Instant;

        fn exercise(source: &str, target: Target) {
            let fifo = std::env::temp_dir().join(format!(
                "pl_native_fifo_{}_{}_{}.fifo",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
                match target {
                    Target::X86_64 => "x86",
                    Target::Aarch64 => "arm",
                }
            ));
            let _ = std::fs::remove_file(&fifo);
            let status = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
            assert!(status.success());
            let source = source.replace("{fifo}", &fifo.display().to_string());
            let elf = compile_src_with(&source, target);
            let started = Instant::now();
            let output = run_elf(&elf);
            let _ = std::fs::remove_file(&fifo);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "cancelled\n");
            assert_eq!(output.status.code(), Some(0));
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "cancel took {:?}",
                started.elapsed()
            );
        }

        let read_source = "fn main() {\n\
             \x20 let worker = spawn { read_file(\"{fifo}\") }\n\
             \x20 sleep(50)\n\
             \x20 cancel(worker)\n\
             \x20 println(\"cancelled\")\n\
             }";
        let write_source = "fn main() {\n\
             \x20 let worker = spawn { write_file(\"{fifo}\", \"x\") }\n\
             \x20 sleep(50)\n\
             \x20 cancel(worker)\n\
             \x20 println(\"cancelled\")\n\
             }";
        for source in [read_source, write_source] {
            exercise(source, Target::host());
            if Command::new("qemu-aarch64-static")
                .arg("--version")
                .output()
                .is_ok()
            {
                exercise(source, Target::Aarch64);
            }
        }
    }

    #[test]
    fn runs_native_full_handle_ownership() {
        fn exercise(programs: &[&str], target: Target) {
            for source in programs {
                let elf = compile_src_with(source, target);
                let output = run_elf(&elf);
                assert_eq!(String::from_utf8_lossy(&output.stdout), "done\n");
                assert_eq!(output.status.code(), Some(0));
            }
        }

        let programs = [
            "type Box = Wrap(Shared[[Int]]) | Nil\n\
             fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 300000 {\n\
             \x20   let s: Shared[[Int]] = shared([i])\n\
             \x20   let r = %{h: s}\n\
             \x20   let b = Wrap(s)\n\
             \x20   let o = Some(s)\n\
             \x20   let v1 = shared_get(r.h)\n\
             \x20   let n1 = len(v1)\n\
             \x20   match b { Wrap(x) => { let v2 = shared_get(x); let n2 = len(v2) }, Nil => {} }\n\
             \x20   match o { Some(x) => { let v3 = shared_get(x); let n3 = len(v3) }, None => {} }\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 300000 {\n\
             \x20   let inner: Shared[[Int]] = shared([i])\n\
             \x20   let outer: Shared[Shared[[Int]]] = shared(inner)\n\
             \x20   let got = shared_get(outer)\n\
             \x20   let v = shared_get(got)\n\
             \x20   let n1 = len(v)\n\
             \x20   let m: Mutex[Shared[[Int]]] = mutex(inner)\n\
             \x20   mutex_set(m, inner)\n\
             \x20   let got2 = mutex_get(m)\n\
             \x20   let v2 = shared_get(got2)\n\
             \x20   let n2 = len(v2)\n\
             \x20   let ch: Chan[Shared[[Int]]] = chan()\n\
             \x20   send(ch, inner)\n\
             \x20   let got3 = recv(ch)\n\
             \x20   let v3 = shared_get(got3)\n\
             \x20   let n3 = len(v3)\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 300000 {\n\
             \x20   let s: Shared[[Int]] = shared([i])\n\
             \x20   let xs = [s]\n\
             \x20   let mapped = xs | map (h -> h)\n\
             \x20   let n1 = len(mapped)\n\
             \x20   let recs = [%{keep: i % 2 == 0, h: s}]\n\
             \x20   let kept = recs | where (r -> r.keep)\n\
             \x20   let n2 = len(kept)\n\
             \x20   let a = take([s, s], 1)\n\
             \x20   let n3 = len(a)\n\
             \x20   let b = drop([s, s], 1)\n\
             \x20   let n4 = len(b)\n\
             \x20   let h = head([s, s])\n\
             \x20   let v = shared_get(h)\n\
             \x20   let n5 = len(v)\n\
             \x20   let l = last([s, s])\n\
             \x20   let v2 = shared_get(l)\n\
             \x20   let n6 = len(v2)\n\
             \x20   let p = push([s], s)\n\
             \x20   let n7 = len(p)\n\
             \x20   let rev = reverse([s])\n\
             \x20   let n8 = len(rev)\n\
             \x20   [s] | each (h -> assert(true))\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 400000 {\n\
             \x20   let s: Shared[[Int]] = shared([i])\n\
             \x20   let n = len(shared_get(s))\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 100 {\n\
             \x20   let xs = range(0, 100000)\n\
             \x20   let s: Shared[[Int]] = shared(xs)\n\
             \x20   let t = spawn {\n\
             \x20     let v = shared_get(s)\n\
             \x20     len(v)\n\
             \x20   }\n\
             \x20   let n = await t\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
        ];
        exercise(&programs, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(&programs, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_ref_ownership() {
        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let output = run_elf(&elf);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "done\n");
            assert_eq!(output.status.code(), Some(0));
        }

        let sources = [
            "fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 300000 {\n\
             \x20   let r = &(\"a\" + \"b\")\n\
             \x20   let r2 = r\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
            "fn identity_ref(x: &Int) -> &Int { x }\n\
             fn main() {\n\
             \x20 let mut i = 0\n\
             \x20 while i < 300000 {\n\
             \x20   let x = i\n\
             \x20   let r = identity_ref(&x)\n\
             \x20   let xs = [&(\"a\" + \"b\")]\n\
             \x20   let rec = %{r: &(\"c\" + \"d\")}\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 println(\"done\")\n\
             }",
        ];
        for source in sources {
            exercise(source, Target::host());
            if Command::new("qemu-aarch64-static")
                .arg("--version")
                .output()
                .is_ok()
            {
                exercise(source, Target::Aarch64);
            }
        }
    }

    #[test]
    fn runs_native_mutable_ref_aggregates_and_returns() {
        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let output = run_elf(&elf);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "3\n");
            assert_eq!(output.status.code(), Some(0));
        }

        let source = "fn identity_mut(x: &mut Int) -> &mut Int { x }\n\
             fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = identity_mut(&mut x)\n\
             \x20 *r := 2\n\
             \x20 let rec = %{r: &mut x}\n\
             \x20 *rec.r := 3\n\
             \x20 println(*rec.r)\n\
             }";
        exercise(source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(source, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_borrowed_pipelines() {
        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let output = run_elf(&elf);
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                "3\n2\n3\n1\n3\n2\n2\n4\n3\na,b\n2\n"
            );
            assert_eq!(output.status.code(), Some(0));
        }

        let source = "fn main() {\n\
             \x20 let r = %{xs: [1, 2, 3]}\n\
             \x20 let mapped = r.xs | map (x -> x + 1)\n\
             \x20 println(len(mapped))\n\
             \x20 let kept = r.xs | where (x -> x > 1)\n\
             \x20 println(len(kept))\n\
             \x20 let rev = r.xs | reverse\n\
             \x20 println(head(rev))\n\
             \x20 let h = r.xs | head\n\
             \x20 println(h)\n\
             \x20 let l = r.xs | last\n\
             \x20 println(l)\n\
             \x20 let t = r.xs | take(2)\n\
             \x20 println(len(t))\n\
             \x20 let d = r.xs | drop(1)\n\
             \x20 println(len(d))\n\
             \x20 let p = r.xs | push(4)\n\
             \x20 println(len(p))\n\
             \x20 println(len(r.xs))\n\
             \x20 let strs = %{xs: [\"a\", \"b\"]}\n\
             \x20 println(strs.xs | join(\",\"))\n\
             \x20 println(len(strs.xs))\n\
             }";
        exercise(source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(source, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_owned_return_and_bytes_view() {
        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let output = run_elf(&elf);
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                "xxx\nabc\n3\nabc\n3\n"
            );
            assert_eq!(output.status.code(), Some(0));
        }

        let source = "fn go(n: Int, out: Str) -> Str {\n\
             \x20 if n == 0 { out } else { go(n - 1, out + \"x\") }\n\
             }\n\
             fn main() {\n\
             \x20 println(go(3, \"\"))\n\
             \x20 let data = b\"abc\"\n\
             \x20 let text = bytes_to_str(&data)\n\
             \x20 println(text)\n\
             \x20 println(bytes_len(&data))\n\
             \x20 let copy = clone(data)\n\
             \x20 println(bytes_to_str(&copy))\n\
             \x20 println(bytes_len(&data))\n\
             }";
        exercise(source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(source, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_hexdump_example() {
        fn exercise(source: &str, target: Target) {
            use std::io::Write;
            use std::process::Stdio;

            let elf = compile_src_with(source, target);
            let path = std::env::temp_dir().join(format!(
                "pl_native_hexdump_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let data_path = std::env::temp_dir().join(format!(
                "pl_native_hexdump_{}_{}.bin",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            std::fs::write(&data_path, b"Hello, hexdump!\nmore").expect("write data");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }

            let Some(mut file_command) = runner(target, &path) else {
                return;
            };
            file_command.arg(&data_path);
            let file_output = run_command(file_command);
            assert_eq!(
                String::from_utf8_lossy(&file_output.stdout),
                "00000000  48 65 6c 6c 6f 2c 20 68  65 78 64 75 6d 70 21 0a  |Hello, hexdump!.|\n00000010  6d 6f 72 65                                       |more            |\n"
            );
            assert_eq!(file_output.status.code(), Some(0));

            let Some(mut stdin_command) = runner(target, &path) else {
                return;
            };
            let mut child = stdin_command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("spawn hexdump");
            child
                .stdin
                .take()
                .expect("stdin")
                .write_all(b"Hello")
                .expect("write stdin");
            let stdin_output = child.wait_with_output().expect("wait hexdump");
            assert_eq!(
                String::from_utf8_lossy(&stdin_output.stdout),
                "00000000  48 65 6c 6c 6f                                    |Hello           |\n"
            );
            assert_eq!(stdin_output.status.code(), Some(0));

            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(&data_path);
        }

        let source = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/hexdump.kn"
        ))
        .expect("read hexdump example");
        exercise(&source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(&source, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_base64_example() {
        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let output = run_elf(&elf);
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                " ->  -> \nf -> Zg== -> f\nfo -> Zm8= -> fo\nfoo -> Zm9v -> foo\nHello, Skein! -> SGVsbG8sIFNrZWluIQ== -> Hello, Skein!\nSkein language -> U2tlaW4gbGFuZ3VhZ2U= -> Skein language\n"
            );
            assert_eq!(output.status.code(), Some(0));
        }

        let source = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/base64.kn"
        ))
        .expect("read base64 example");
        exercise(&source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(&source, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_non_capturing_lambdas() {
        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let output = run_elf(&elf);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "2\n");
            assert_eq!(output.status.code(), Some(0));
        }

        let source = "fn apply(f: fn(Int) -> Int, x: Int) -> Int { f(x) }\n\
             fn main() { println(apply((y -> y + 1), 1)) }";
        exercise(source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(source, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_function_pointers_and_namespace_aliases() {
        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let output = run_elf(&elf);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "3\n2\n11\n6\n");
            assert_eq!(output.status.code(), Some(0));
        }

        let source = "mod m {\n\
             \x20 pub fn f() -> Int { 1 }\n\
             \x20 pub fn g() -> Int { 2 }\n\
             }\n\
             use m::{f as one, g}\n\
             fn inc(x: Int) -> Int { x + 1 }\n\
             fn apply(f: fn(Int) -> Int, x: Int) -> Int { f(x) }\n\
             fn apply2(f: fn(Int) -> Int, x: Int) -> Int { apply(f, x) }\n\
             fn get() -> fn(Int) -> Int { inc }\n\
             fn main() {\n\
             \x20 println(one() + g())\n\
             \x20 println(apply(inc, 1))\n\
             \x20 println(apply2(inc, 10))\n\
             \x20 println(get()(5))\n\
             }";
        exercise(source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(source, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_handle_copy_semantics() {
        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let output = run_elf(&elf);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "0\n7\n7\n7\n2\n");
            assert_eq!(output.status.code(), Some(0));
        }

        let source = "fn ignore(s: Shared[Int]) -> Int { 0 }\n\
             fn identity(s: Shared[Int]) -> Shared[Int] { s }\n\
             fn main() {\n\
             \x20 let s: Shared[Int] = shared(7)\n\
             \x20 println(ignore(s))\n\
             \x20 println(shared_get(s))\n\
             \x20 let t = identity(s)\n\
             \x20 println(shared_get(t))\n\
             \x20 let xs = [s, t]\n\
             \x20 println(shared_get(head(xs)))\n\
             \x20 let m: Mutex[Int] = mutex(1)\n\
             \x20 let n = m\n\
             \x20 mutex_set(n, 2)\n\
             \x20 println(mutex_get(m))\n\
             }";
        exercise(source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(source, Target::Aarch64);
        }
    }

    #[test]
    fn cancels_native_blocking_tcp_accept() {
        use std::time::Instant;

        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let started = Instant::now();
            let output = run_elf(&elf);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "cancelled\n");
            assert_eq!(output.status.code(), Some(0));
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "cancel took {:?}",
                started.elapsed()
            );
        }

        let source = "fn main() {\n\
             \x20 let worker = spawn {\n\
             \x20   let listener = tcp_listen(\"127.0.0.1:0\")\n\
             \x20   tcp_accept(listener)\n\
             \x20 }\n\
             \x20 sleep(50)\n\
             \x20 cancel(worker)\n\
             \x20 println(\"cancelled\")\n\
             }";
        exercise(source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(source, Target::Aarch64);
        }
    }

    #[test]
    fn cancels_native_blocking_tcp_cloned_listener() {
        use std::time::Instant;

        fn exercise(source: &str, target: Target) {
            let elf = compile_src_with(source, target);
            let started = Instant::now();
            let output = run_elf(&elf);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "cancelled\n");
            assert_eq!(output.status.code(), Some(0));
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "cancel took {:?}",
                started.elapsed()
            );
        }

        let source = "fn main() {\n\
             \x20 let listener = tcp_listen(\"127.0.0.1:0\")\n\
             \x20 let worker = spawn {\n\
             \x20   let s = tcp_accept(listener)\n\
             \x20   tcp_close(s)\n\
             \x20 }\n\
             \x20 sleep(50)\n\
             \x20 cancel(worker)\n\
             \x20 println(\"cancelled\")\n\
             \x20 tcp_close(listener)\n\
             }";
        exercise(source, Target::host());
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            exercise(source, Target::Aarch64);
        }
    }

    #[test]
    fn runs_native_tcp() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::process::Stdio;

        fn exercise(mut command: Command) {
            let mut child = command
                .stdout(Stdio::piped())
                .spawn()
                .expect("spawn tcp server");
            let stdout = child.stdout.take().expect("stdout");
            let mut reader = BufReader::new(stdout);
            let mut address = String::new();
            reader.read_line(&mut address).expect("local addr");
            let address = address.trim().to_string();
            assert!(address.contains(':'), "bad address: {address}");
            for (request, response) in [("ping1\n", b"pong1\n"), ("ping2\n", b"pong2\n")] {
                let mut stream = std::net::TcpStream::connect(&address).expect("connect");
                stream.write_all(request.as_bytes()).expect("write");
                let mut buf = [0u8; 6];
                stream.read_exact(&mut buf).expect("read response");
                assert_eq!(&buf, response);
            }
            let mut rest = String::new();
            reader.read_to_string(&mut rest).expect("rest");
            let status = child.wait().expect("wait");
            assert_eq!(status.code(), Some(0));
            assert!(rest.contains("ping1"), "server output: {rest:?}");
            assert!(rest.contains("ping2"), "server output: {rest:?}");
        }

        let source = "fn main() {\n\
             \x20 let listener = tcp_listen(\"127.0.0.1:0\")\n\
             \x20 println(tcp_local_addr(listener))\n\
             \x20 let s1 = tcp_accept(listener)\n\
             \x20 println(tcp_read_line(s1))\n\
             \x20 tcp_write(s1, \"pong1\\n\")\n\
             \x20 tcp_close(s1)\n\
             \x20 let s2 = tcp_accept(listener)\n\
             \x20 println(tcp_read_line(s2))\n\
             \x20 tcp_write(s2, \"pong2\\n\")\n\
             \x20 tcp_close(s2)\n\
             \x20 tcp_close(listener)\n\
             }";
        let elf = compile_src(source);
        let path = std::env::temp_dir().join(format!(
            "pl_native_tcp_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, &elf).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        exercise(Command::new(&path));
        let _ = std::fs::remove_file(&path);

        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_ok()
        {
            let elf = compile_src_with(source, Target::Aarch64);
            let path = std::env::temp_dir().join(format!(
                "pl_native_arm_tcp_{}_{}.elf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, &elf).expect("write elf");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            }
            let mut command = Command::new("qemu-aarch64-static");
            command.arg(&path);
            exercise(command);
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn runs_native_str_interpolation() {
        let elf = compile_src(
            "fn greet(name: Str) -> Str { \"hello, {name}!\" }\n\
             fn main() {\n\
             \x20 let name = \"Ada\"\n\
             \x20 println(greet(name))\n\
             \x20 println(\"literal {{braces}}\")\n\
             \x20 let who = \"Skein\"\n\
             \x20 println(\"hi {who}\")\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "hello, Ada!\nliteral {braces}\nhi Skein\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_int_interpolation() {
        let elf = compile_src(
            "fn main() {\n\
             \x20 let n = 42\n\
             \x20 let neg = -7\n\
             \x20 println(\"n = {n}, neg = {neg}\")\n\
             }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "n = 42, neg = -7\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn rejects_native_interpolation() {
        let program =
            pl_parser::parse_source("fn main() {\n  let x = [1, 2]\n  println(\"x = {x}\")\n}")
                .expect("parse");
        let error = pl_ir::lower(&program).unwrap_err();
        assert!(error.message.contains("Str/Int/Bool/Char"), "{error:?}");
    }

    #[test]
    fn runs_native_exit() {
        let elf = compile_src(
            "fn main() {\n\
             \x20 println(\"before\")\n\
             \x20 exit(7)\n\
             \x20 println(\"after\")\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "before\n");
        assert_eq!(output.status.code(), Some(7));
    }

    #[test]
    fn runs_native_aarch64_when_qemu_is_available() {
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let elf = compile_src_with(
            "type Pair = One(Int) | Two(Int, Int)\n\
             fn score(pair: Pair) -> Int {\n\
             \x20 match pair { One(x) => x, Two(a, b) => a + b }\n\
             \x20 }\n\
             fn main(args: [Str]) -> Int {\n\
             \x20 println(\"arm\")\n\
             \x20 let xs = [1, 2, 3]\n\
             \x20 for x in xs { println(x) }\n\
             \x20 println(score(Two(4, 5)))\n\
             \x20 for arg in args { println(arg) }\n\
             \x20 0\n\
             \x20 }",
            Target::Aarch64,
        );
        assert_eq!(u16::from_le_bytes(elf[18..20].try_into().unwrap()), 183);
        let file = object::File::parse(&*elf).expect("valid ELF");
        let sections: Vec<&str> = file.sections().filter_map(|s| s.name().ok()).collect();
        assert!(sections.contains(&".symtab"));
        assert!(sections.contains(&".strtab"));
        let symbols: Vec<&str> = file.symbols().filter_map(|s| s.name().ok()).collect();
        assert!(symbols.contains(&"main"));
        let path = std::env::temp_dir().join(format!(
            "pl_native_arm_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, &elf).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let mut command = Command::new("qemu-aarch64-static");
        command.arg(&path).arg("one");
        let output = run_command(command);
        let _ = std::fs::remove_file(path);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "arm\n1\n2\n3\n9\none\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_panic_backtrace_aarch64_when_qemu_is_available() {
        if Command::new("qemu-aarch64-static")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let elf = compile_src_with(
            "fn inner() -> Int {\n\
             \x20 panic(\"boom\")\n\
             }\n\
             fn middle() -> Int {\n\
             \x20 inner()\n\
             }\n\
             fn main() {\n\
             \x20 println(middle())\n\
             }",
            Target::Aarch64,
        );
        let path = std::env::temp_dir().join(format!(
            "pl_native_arm_trace_{}_{}.elf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, &elf).expect("write elf");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let mut command = Command::new("qemu-aarch64-static");
        command.arg(&path);
        let output = run_command(command);
        let _ = std::fs::remove_file(path);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "boom\ninner\nmiddle\nmain\n"
        );
        assert_eq!(output.status.code(), Some(101));
    }

    #[test]
    fn runs_native_bool_print() {
        let elf = compile_src(
            "fn main() -> Int {\n\
             \x20 println(true)\n\
             \x20 println(3 < 4)\n\
             \x20 println(false)\n\
             \x20 0\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "true\ntrue\nfalse\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_short_circuit() {
        let elf = compile_src(
            "fn side() -> Bool {\n\
             \x20 println(\"side\")\n\
             \x20 true\n\
             \x20 }\n\
             fn main() -> Int {\n\
             \x20 let a = false && side()\n\
             \x20 let b = true || side()\n\
             \x20 println(\"done\")\n\
             \x20 0\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "done\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn runs_native_while_loop() {
        let elf = compile_src(
            "fn main() -> Int {\n\
             \x20 let sum = 0\n\
             \x20 let i = 1\n\
             \x20 while i <= 5 {\n\
             \x20   sum := sum + i\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 sum\n\
             \x20 }",
        );
        let output = run_elf(&elf);
        assert_eq!(output.status.code(), Some(15));
    }
}

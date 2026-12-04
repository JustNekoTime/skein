//! Cranelift backend и минимальный ELF-линкер для M4a.
//!
//! Наружу отдаётся готовый статический ELF для x86-64 Linux. Код не
//! использует libc: `_start`, `write` и `exit` реализованы syscall-заглушками.

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use cranelift_codegen::Context;
use cranelift_codegen::entity::EntityRef;
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types as cl;
use cranelift_codegen::ir::{
    AbiParam, Function as ClFunction, InstBuilder, Signature, UserFuncName, Value,
};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module, default_libcall_names};
use cranelift_object::{ObjectBuilder, ObjectModule};
use object::read::{Object as _, ObjectSection as _, ObjectSymbol as _};
use object::{RelocationKind, RelocationTarget, SectionIndex, SectionKind, SymbolIndex};
use pl_ir::{BinaryOp, Inst, Type, UnaryOp};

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

/// Скомпилировать IR в статический ELF x86-64.
pub fn compile(module: &pl_ir::Module) -> Result<Vec<u8>, CodegenError> {
    let object = emit_object(module)?;
    link_object(&object)
}

fn cl_type(ty: Type) -> Option<cl::Type> {
    match ty {
        Type::Int => Some(cl::I64),
        Type::Bool => Some(cl::I8),
        Type::Unit => None,
    }
}

/// Unit-функции всё равно возвращают i64 (0), чтобы `_start` мог
/// единообразно забрать код возврата из `rax`.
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
    data_ids: HashMap<String, DataId>,
}

fn emit_object(module: &pl_ir::Module) -> Result<Vec<u8>, CodegenError> {
    let mut flag_builder = settings::builder();
    flag_builder
        .set("is_pic", "false")
        .map_err(|error| CodegenError::new(format!("cranelift flags: {error}")))?;
    flag_builder
        .set("opt_level", "none")
        .map_err(|error| CodegenError::new(format!("cranelift flags: {error}")))?;
    let isa_builder = cranelift_codegen::isa::lookup_by_name("x86_64-unknown-linux-gnu")
        .map_err(|error| CodegenError::new(format!("x86_64 target: {error}")))?;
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
                    "не удалось объявить функцию `{}`: {error}",
                    function.name
                ))
            })?;
        func_ids.insert(function.name.clone(), id);
    }

    let mut strings = BTreeSet::new();
    for function in &module.functions {
        for inst in &function.body {
            if let Inst::PrintStr(text) = inst {
                strings.insert(text.clone());
            }
        }
    }
    let mut data_ids = HashMap::new();
    for (index, text) in strings.into_iter().enumerate() {
        let name = format!("pl_str_{index}");
        let id = object_module
            .declare_data(&name, Linkage::Local, false, false)
            .map_err(|error| CodegenError::new(format!("declare {name}: {error}")))?;
        let mut data = DataDescription::new();
        data.define(text.as_bytes().to_vec().into_boxed_slice());
        data.set_align(1);
        object_module
            .define_data(id, &data)
            .map_err(|error| CodegenError::new(format!("define {name}: {error}")))?;
        data_ids.insert(text, id);
    }

    let mut compiled = CompiledModule {
        module: object_module,
        func_ids,
        print_id,
        print_int_id,
        data_ids,
    };

    for function in &module.functions {
        compile_function(&mut compiled, function)?;
    }

    let product = compiled.module.finish();
    product
        .emit()
        .map_err(|error| CodegenError::new(format!("object emit: {error}")))
}

fn compile_function(
    compiled: &mut CompiledModule,
    function: &pl_ir::Function,
) -> Result<(), CodegenError> {
    let func_id = *compiled
        .func_ids
        .get(&function.name)
        .ok_or_else(|| CodegenError::new(format!("функция `{}` не объявлена", function.name)))?;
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
                "Unit-регистр в `{}` не поддерживается",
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

    for inst in &function.body {
        if let Inst::Label(label) = inst {
            let block = *blocks
                .get(&label.0)
                .ok_or_else(|| CodegenError::new("метка без блока"))?;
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
            // Код после terminator'а недостижим. Даём ему отдельный блок,
            // чтобы Cranelift не ругался на инструкции после return/jump.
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
            Inst::Copy { dst, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::Binary { dst, op, lhs, rhs } => {
                let left = builder.use_var(variables[lhs.0 as usize]);
                let right = builder.use_var(variables[rhs.0 as usize]);
                let ty = function
                    .reg_type(*dst)
                    .ok_or_else(|| CodegenError::new("тип регистра неизвестен"))?;
                let value = emit_binary(&mut builder, *op, ty, left, right);
                builder.def_var(variables[dst.0 as usize], value);
            }
            Inst::Unary { dst, op, src } => {
                let value = builder.use_var(variables[src.0 as usize]);
                let value = match op {
                    UnaryOp::Neg => builder.ins().ineg(value),
                    UnaryOp::Not => {
                        let one = builder.ins().iconst(cl::I8, 1);
                        builder.ins().bxor(value, one)
                    }
                };
                builder.def_var(variables[dst.0 as usize], value);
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
                } else {
                    let id = *compiled.func_ids.get(name).ok_or_else(|| {
                        CodegenError::new(format!("неизвестная функция `{name}` в IR"))
                    })?;
                    compiled.module.declare_func_in_func(id, builder.func)
                };
                let call = builder.ins().call(callee, &args);
                if let Some(dst) = dst {
                    let result = builder
                        .inst_results(call)
                        .first()
                        .copied()
                        .ok_or_else(|| CodegenError::new("функция не вернула значение"))?;
                    builder.def_var(variables[dst.0 as usize], result);
                }
            }
            Inst::PrintStr(text) => {
                let data_id = *compiled
                    .data_ids
                    .get(text)
                    .ok_or_else(|| CodegenError::new("строка не объявлена"))?;
                let global = compiled.module.declare_data_in_func(data_id, builder.func);
                let ptr = builder.ins().global_value(cl::I64, global);
                let len = builder.ins().iconst(cl::I64, text.len() as i64);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.print_id, builder.func);
                builder.ins().call(print, &[ptr, len]);
            }
            Inst::PrintInt(reg) => {
                let value = builder.use_var(variables[reg.0 as usize]);
                let print = compiled
                    .module
                    .declare_func_in_func(compiled.print_int_id, builder.func);
                builder.ins().call(print, &[value]);
            }
            Inst::Label(_) => unreachable!("handled above"),
            Inst::Jump(label) => {
                let block = *blocks
                    .get(&label.0)
                    .ok_or_else(|| CodegenError::new("переход на неизвестную метку"))?;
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
                    .ok_or_else(|| CodegenError::new("нет then-метки"))?;
                let else_block = *blocks
                    .get(&else_label.0)
                    .ok_or_else(|| CodegenError::new("нет else-метки"))?;
                builder.ins().brif(cond, then_block, &[], else_block, &[]);
                filled = true;
            }
            Inst::Return(value) => {
                let value = match value {
                    Some(reg) => builder.use_var(variables[reg.0 as usize]),
                    None => builder.ins().iconst(cl::I64, 0),
                };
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
            CodegenError::new(format!(
                "не удалось скомпилировать `{}`: {error}",
                function.name
            ))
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
// Минимальный ELF-линкер
// ---------------------------------------------------------------------

const ELF_BASE: u64 = 0x400000;
const ELF_TEXT_OFFSET: u64 = 0x1000;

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

fn link_object(object_bytes: &[u8]) -> Result<Vec<u8>, CodegenError> {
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

    let mut output = vec![0u8; ELF_TEXT_OFFSET as usize];
    let start_address = ELF_BASE + ELF_TEXT_OFFSET;
    let start_stub = start_stub();
    output.extend_from_slice(&start_stub);

    let print_address = align_output(&mut output, 16);
    let print_stub = print_stub();
    output.extend_from_slice(&print_stub);

    let print_int_address = align_output(&mut output, 16);
    let print_int_stub = print_int_stub();
    output.extend_from_slice(&print_int_stub);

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
    externals.insert(
        "pl_print".to_string(),
        (ELF_BASE + print_address as u64) as u64,
    );
    externals.insert(
        "pl_println_int".to_string(),
        ELF_BASE + print_int_address as u64,
    );
    let main_address = file
        .symbols()
        .find(|symbol| symbol.name().ok() == Some("main"))
        .map(|symbol| {
            let section_index = symbol
                .section_index()
                .ok_or_else(|| CodegenError::new("main без секции"))?;
            let section = sections
                .iter()
                .find(|section| section.index == section_index)
                .ok_or_else(|| CodegenError::new("секция main не найдена"))?;
            Ok::<u64, CodegenError>(section.address + symbol.address())
        })
        .transpose()?
        .ok_or_else(|| CodegenError::new("в объекте нет символа `main`"))?;

    // `_start` вызывает main по rel32.
    let call_offset = ELF_TEXT_OFFSET as usize + 1;
    let displacement = main_address as i64 - (start_address as i64 + 5);
    let displacement = i32::try_from(displacement)
        .map_err(|_| CodegenError::new("main слишком далеко от _start"))?;
    output[call_offset..call_offset + 4].copy_from_slice(&displacement.to_le_bytes());

    let mut symbol_names = HashMap::new();
    for symbol in file.symbols() {
        if let Ok(name) = symbol.name() {
            symbol_names.insert(symbol.index(), name.to_string());
        }
    }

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
            let target = match relocation.target() {
                RelocationTarget::Symbol(index) => {
                    resolve_symbol(index, &symbol_addresses, &symbol_names, &externals)?
                }
                RelocationTarget::Section(index) => *section_addresses
                    .get(&index)
                    .ok_or_else(|| CodegenError::new("секция релокации не найдена"))?,
                RelocationTarget::Absolute => 0,
                _ => {
                    return Err(CodegenError::new("неизвестная цель релокации"));
                }
            };
            let place = section.address + offset;
            apply_relocation(&mut data, *offset as usize, relocation, target, place)?;
        }
        let start = section.file_offset;
        output[start..start + data.len()].copy_from_slice(&data);
    }

    let file_size = output.len() as u64;
    let mut segments = vec![ProgramSegment {
        offset: 0,
        vaddr: ELF_BASE,
        file_size: text_end as u64,
        mem_size: text_end as u64,
        flags: 5, // R | X
    }];
    if has_rw {
        let rw_file_size = file_size.saturating_sub(data_start as u64);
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
    write_elf_header(&mut output, start_address, &segments);
    Ok(output)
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
            "не удалось разрешить внешний символ `{name}`"
        )));
    }
    Err(CodegenError::new("релокация на неизвестный символ"))
}

fn apply_relocation(
    data: &mut [u8],
    offset: usize,
    relocation: &object::Relocation,
    symbol: u64,
    place: u64,
) -> Result<(), CodegenError> {
    let implicit = if relocation.has_implicit_addend() {
        read_implicit_addend(data, offset, relocation.size())?
    } else {
        0
    };
    let addend = relocation.addend() + implicit;
    let value = match relocation.kind() {
        RelocationKind::Relative | RelocationKind::PltRelative => {
            (symbol as i64).wrapping_add(addend) - place as i64
        }
        RelocationKind::Absolute => (symbol as i64).wrapping_add(addend),
        other => {
            return Err(CodegenError::new(format!(
                "неподдерживаемая релокация {other:?}"
            )));
        }
    };
    match relocation.size() {
        32 => {
            let value = i32::try_from(value)
                .map_err(|_| CodegenError::new("32-битная релокация не помещается в диапазон"))?;
            if offset + 4 > data.len() {
                return Err(CodegenError::new("релокация за концом секции"));
            }
            data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        64 => {
            if offset + 8 > data.len() {
                return Err(CodegenError::new("релокация за концом секции"));
            }
            data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        size => {
            return Err(CodegenError::new(format!(
                "неподдерживаемый размер релокации {size}"
            )));
        }
    }
    Ok(())
}

fn read_implicit_addend(data: &[u8], offset: usize, size: u8) -> Result<i64, CodegenError> {
    match size {
        32 => {
            let bytes: [u8; 4] = data
                .get(offset..offset + 4)
                .ok_or_else(|| CodegenError::new("addend за концом секции"))?
                .try_into()
                .expect("slice length");
            Ok(i64::from(i32::from_le_bytes(bytes)))
        }
        64 => {
            let bytes: [u8; 8] = data
                .get(offset..offset + 8)
                .ok_or_else(|| CodegenError::new("addend за концом секции"))?
                .try_into()
                .expect("slice length");
            Ok(i64::from_le_bytes(bytes))
        }
        _ => Err(CodegenError::new("неизвестный размер addend")),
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

fn write_elf_header(output: &mut [u8], entry: u64, segments: &[ProgramSegment]) {
    output[0..4].copy_from_slice(b"\x7fELF");
    output[4] = 2; // ELFCLASS64
    output[5] = 1; // ELFDATA2LSB
    output[6] = 1; // EV_CURRENT
    output[7] = 0; // System V ABI
    // e_type = ET_EXEC
    output[16..18].copy_from_slice(&2u16.to_le_bytes());
    // e_machine = EM_X86_64
    output[18..20].copy_from_slice(&62u16.to_le_bytes());
    // e_version
    output[20..24].copy_from_slice(&1u32.to_le_bytes());
    // e_entry
    output[24..32].copy_from_slice(&entry.to_le_bytes());
    // e_phoff
    output[32..40].copy_from_slice(&64u64.to_le_bytes());
    // e_shoff = 0
    // e_flags = 0
    // e_ehsize
    output[52..54].copy_from_slice(&64u16.to_le_bytes());
    // e_phentsize
    output[54..56].copy_from_slice(&56u16.to_le_bytes());
    // e_phnum
    output[56..58].copy_from_slice(&(segments.len() as u16).to_le_bytes());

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

fn start_stub() -> Vec<u8> {
    // call main; mov edi, eax; mov eax, 60; syscall
    vec![
        0xE8, 0, 0, 0, 0, // call rel32 (patched)
        0x89, 0xC7, // mov edi, eax
        0xB8, 0x3C, 0x00, 0x00, 0x00, // mov eax, 60
        0x0F, 0x05, // syscall
    ]
}

fn print_stub() -> Vec<u8> {
    // rdi = ptr, rsi = len
    // mov edx, esi; mov rsi, rdi; mov edi, 1; mov eax, 1; syscall; ret
    vec![
        0x89, 0xF2, // mov edx, esi
        0x48, 0x89, 0xFE, // mov rsi, rdi
        0xBF, 0x01, 0x00, 0x00, 0x00, // mov edi, 1
        0xB8, 0x01, 0x00, 0x00, 0x00, // mov eax, 1
        0x0F, 0x05, // syscall
        0xC3, // ret
    ]
}

fn print_int_stub() -> Vec<u8> {
    // pl_println_int(i64): печатает знаковое число в десятичном виде и '\n'.
    // Исходник: crates/pl-codegen/runtime/print_int.s.
    vec![
        0x48, 0x83, 0xEC, 0x30, // sub rsp, 48
        0x48, 0x89, 0xF8, // mov rax, rdi
        0x45, 0x31, 0xC0, // xor r8d, r8d
        0x48, 0x85, 0xC0, // test rax, rax
        0x79, 0x09, // jns .positive
        0x41, 0xB8, 0x01, 0x00, 0x00, 0x00, // mov r8d, 1
        0x48, 0xF7, 0xD8, // neg rax
        // .positive:
        0x4C, 0x8D, 0x4C, 0x24, 0x28, // lea r9, [rsp+40]
        0x4C, 0x89, 0xCE, // mov rsi, r9
        0x49, 0xC7, 0xC2, 0x0A, 0x00, 0x00, 0x00, // mov r10, 10
        // .convert:
        0x31, 0xD2, // xor edx, edx
        0x49, 0xF7, 0xF2, // div r10
        0x80, 0xC2, 0x30, // add dl, '0'
        0x48, 0xFF, 0xCE, // dec rsi
        0x88, 0x16, // mov [rsi], dl
        0x48, 0x85, 0xC0, // test rax, rax
        0x75, 0xEE, // jnz .convert
        0x45, 0x85, 0xC0, // test r8d, r8d
        0x74, 0x06, // jz .write
        0x48, 0xFF, 0xCE, // dec rsi
        0xC6, 0x06, 0x2D, // mov byte [rsi], '-'
        // .write:
        0x4C, 0x89, 0xCA, // mov rdx, r9
        0x48, 0x29, 0xF2, // sub rdx, rsi
        0xBF, 0x01, 0x00, 0x00, 0x00, // mov edi, 1
        0xB8, 0x01, 0x00, 0x00, 0x00, // mov eax, 1 (write)
        0x0F, 0x05, // syscall
        0xC6, 0x44, 0x24, 0x28, 0x0A, // mov byte [rsp+40], '\n'
        0x48, 0x8D, 0x74, 0x24, 0x28, // lea rsi, [rsp+40]
        0xBA, 0x01, 0x00, 0x00, 0x00, // mov edx, 1
        0xBF, 0x01, 0x00, 0x00, 0x00, // mov edi, 1
        0xB8, 0x01, 0x00, 0x00, 0x00, // mov eax, 1 (write)
        0x0F, 0x05, // syscall
        0x48, 0x83, 0xC4, 0x30, // add rsp, 48
        0xC3, // ret
    ]
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    use super::*;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn compile_src(source: &str) -> Vec<u8> {
        let program = pl_parser::parse_source(source).expect("parse");
        let module = pl_ir::lower(&program).expect("lower");
        compile(&module).expect("compile")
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

    fn run_elf(bytes: &[u8]) -> std::process::Output {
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
        let output = Command::new(&path).output().expect("run native binary");
        let _ = std::fs::remove_file(path);
        output
    }

    #[test]
    fn runs_native_hello() {
        let elf = compile_src("fn main() {\n  println(\"hello, native pl\")\n}");
        let file = object::File::parse(&*elf).expect("valid ELF");
        assert_eq!(file.entry(), 0x401000);
        let headers = program_headers(&elf);
        assert_eq!(headers.len(), 2);
        assert_eq!(headers[0].0, 5, "text: R|X");
        assert_eq!(headers[1].0, 6, "data: R|W");
        assert!(headers[1].2 > 0);
        assert!(headers.iter().all(|(flags, _, _)| flags & 7 != 7));
        let output = run_elf(&elf);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "hello, native pl\n"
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

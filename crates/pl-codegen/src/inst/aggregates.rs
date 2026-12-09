//! Lowering of record, ADT, tuple and reference instructions.

use super::*;

pub(crate) fn emit_field_store(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    base: &pl_ir::Reg,
    offset: &u32,
    value: &pl_ir::Reg,
    ty: &ElemType,
) -> Result<(), CodegenError> {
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
    Ok(())
}
pub(crate) fn emit_to_raw(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    ty: &ElemType,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let value = match ty {
        ElemType::Float => builder.ins().bitcast(cl::I64, MemFlags::new(), src),
        ElemType::Bool => builder.ins().uextend(cl::I64, src),
        _ => src,
    };
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_shared_copy(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.shared_copy_str_id, builder.func);
    let call = builder.ins().call(callee, &[src]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_from_raw(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    ty: &ElemType,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let value = match ty {
        ElemType::Float => builder.ins().bitcast(cl::F64, MemFlags::new(), src),
        ElemType::Bool => builder.ins().ireduce(cl::I8, src),
        _ => src,
    };
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_record_make(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    record: &pl_ir::RecordId,
    values: &[pl_ir::Reg],
) -> Result<(), CodegenError> {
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
    Ok(())
}
pub(crate) fn emit_box_new(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    value: &Option<pl_ir::Reg>,
    ty: &Type,
) -> Result<(), CodegenError> {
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
    Ok(())
}
pub(crate) fn emit_load_ref(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    ptr: &pl_ir::Reg,
    ty: &Type,
) -> Result<(), CodegenError> {
    let ptr = builder.use_var(variables[ptr.0 as usize]);
    let raw = builder.ins().load(cl::I64, MemFlags::new(), ptr, 0);
    let value = match ty {
        Type::Bool => builder.ins().ireduce(cl::I8, raw),
        Type::Float => builder.ins().bitcast(cl::F64, MemFlags::new(), raw),
        _ => raw,
    };
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_store_ref(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    ptr: &pl_ir::Reg,
    value: &pl_ir::Reg,
    ty: &Type,
) -> Result<(), CodegenError> {
    let ptr = builder.use_var(variables[ptr.0 as usize]);
    let mut value = builder.use_var(variables[value.0 as usize]);
    if *ty == Type::Bool {
        value = builder.ins().uextend(cl::I64, value);
    } else if *ty == Type::Float {
        value = builder.ins().bitcast(cl::I64, MemFlags::new(), value);
    }
    builder.ins().store(MemFlags::new(), value, ptr, 0);
    Ok(())
}
pub(crate) fn emit_field_load(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    base: &pl_ir::Reg,
    offset: &u32,
    ty: &ElemType,
) -> Result<(), CodegenError> {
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
    Ok(())
}
pub(crate) fn emit_adt_make(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    adt: &pl_ir::AdtId,
    variant: &u32,
    values: &[pl_ir::Reg],
) -> Result<(), CodegenError> {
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
    for (index, (field, reg)) in variant_layout.fields.iter().zip(values.iter()).enumerate() {
        let mut value = builder.use_var(variables[reg.0 as usize]);
        if *field == ElemType::Bool {
            value = builder.ins().uextend(cl::I64, value);
        }
        builder
            .ins()
            .store(MemFlags::new(), value, ptr, 8 + (index as i32) * 8);
    }
    builder.def_var(variables[dst.0 as usize], ptr);
    Ok(())
}
pub(crate) fn emit_adt_tag(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let value = builder.ins().load(cl::I64, MemFlags::new(), src, 0);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

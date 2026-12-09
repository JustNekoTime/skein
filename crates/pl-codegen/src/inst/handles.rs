//! Lowering of shared handle instructions.

use super::*;

pub(crate) fn emit_handle_new(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    value: &Option<pl_ir::Reg>,
    kind: &u8,
) -> Result<(), CodegenError> {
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
    Ok(())
}
pub(crate) fn emit_handle_get(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    handle: &pl_ir::Reg,
    elem: &ElemType,
    kind: &u8,
) -> Result<(), CodegenError> {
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
    Ok(())
}
pub(crate) fn emit_handle_set(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    handle: &pl_ir::Reg,
    value: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let value = builder.use_var(variables[value.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.mutex_set_id, builder.func);
    builder.ins().call(callee, &[handle, value]);
    Ok(())
}
pub(crate) fn emit_handle_lock(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    handle: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.mutex_lock_id, builder.func);
    builder.ins().call(callee, &[handle]);
    Ok(())
}
pub(crate) fn emit_handle_unlock(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    handle: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.mutex_unlock_id, builder.func);
    builder.ins().call(callee, &[handle]);
    Ok(())
}
pub(crate) fn emit_handle_read_raw(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    handle: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let value = builder.ins().load(cl::I64, MemFlags::new(), handle, 8);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_handle_write_raw(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    handle: &pl_ir::Reg,
    value: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let value = builder.use_var(variables[value.0 as usize]);
    builder.ins().store(MemFlags::new(), value, handle, 8);
    Ok(())
}
pub(crate) fn emit_handle_clone(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    handle: &pl_ir::Reg,
    kind: &u8,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let offset = builder.ins().iconst(cl::I64, handle_ref_offset(*kind));
    let callee = compiled
        .module
        .declare_func_in_func(compiled.handle_clone_id, builder.func);
    builder.ins().call(callee, &[handle, offset]);
    Ok(())
}
pub(crate) fn emit_handle_wrap(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    block: &pl_ir::Reg,
    adt: &pl_ir::AdtId,
    arena: &bool,
) -> Result<(), CodegenError> {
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
    Ok(())
}
pub(crate) fn emit_handle_unref(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    handle: &pl_ir::Reg,
    kind: &u8,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let offset = builder.ins().iconst(cl::I64, handle_ref_offset(*kind));
    let callee = compiled
        .module
        .declare_func_in_func(compiled.handle_unref_id, builder.func);
    let call = builder.ins().call(callee, &[handle, offset]);
    let value = builder.inst_results(call)[0];
    let zero = builder.ins().icmp_imm(IntCC::NotEqual, value, 0);
    builder.def_var(variables[dst.0 as usize], zero);
    Ok(())
}

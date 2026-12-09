//! Lowering of byte string instructions.

use super::*;

pub(crate) fn emit_bytes_len(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_len_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bytes_get(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    index: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let index = builder.use_var(variables[index.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.bytes_get_id, builder.func);
    let call = builder.ins().call(callee, &[value, index]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bytes_slice(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    start: &pl_ir::Reg,
    end: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let start = builder.use_var(variables[start.0 as usize]);
    let end = builder.use_var(variables[end.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.bytes_slice_id, builder.func);
    let call = builder.ins().call(callee, &[value, start, end]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bytes_concat(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    lhs: &pl_ir::Reg,
    rhs: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let lhs = builder.use_var(variables[lhs.0 as usize]);
    let rhs = builder.use_var(variables[rhs.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_concat_id, builder.func);
    let call = builder.ins().call(callee, &[lhs, rhs]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bytes_patch(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    offset: &pl_ir::Reg,
    replacement: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let offset = builder.use_var(variables[offset.0 as usize]);
    let replacement = builder.use_var(variables[replacement.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.bytes_patch_id, builder.func);
    let call = builder.ins().call(callee, &[value, offset, replacement]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bytes_eq(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    lhs: &pl_ir::Reg,
    rhs: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let lhs = builder.use_var(variables[lhs.0 as usize]);
    let rhs = builder.use_var(variables[rhs.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_eq_id, builder.func);
    let call = builder.ins().call(callee, &[lhs, rhs]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bytes_to_str(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.bytes_to_str_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bytes_to_display_str(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.bytes_display_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_read_le(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    inst: &Inst,
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    offset: &pl_ir::Reg,
) -> Result<(), CodegenError> {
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
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_write_le(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    inst: &Inst,
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    offset: &pl_ir::Reg,
    value: &pl_ir::Reg,
) -> Result<(), CodegenError> {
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
    Ok(())
}

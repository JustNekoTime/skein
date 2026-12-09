//! Lowering of constant and copy instructions.

use super::*;

pub(crate) fn emit_const_int(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    value: &i64,
) -> Result<(), CodegenError> {
    let value = builder.ins().iconst(cl::I64, *value);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_const_bool(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    value: &bool,
) -> Result<(), CodegenError> {
    let value = builder.ins().iconst(cl::I8, i64::from(*value));
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_const_float(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    value: &f64,
) -> Result<(), CodegenError> {
    let value = builder.ins().f64const(*value);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_const_str(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    value: &str,
) -> Result<(), CodegenError> {
    let data_id = *compiled
        .data_ids
        .get(value)
        .ok_or_else(|| CodegenError::new("string is not declared"))?;
    let global = compiled.module.declare_data_in_func(data_id, builder.func);
    let ptr = builder.ins().global_value(cl::I64, global);
    builder.def_var(variables[dst.0 as usize], ptr);
    Ok(())
}
pub(crate) fn emit_const_bytes(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    value: &[u8],
) -> Result<(), CodegenError> {
    let data_id = *compiled
        .bytes_data_ids
        .get(value)
        .ok_or_else(|| CodegenError::new("byte literal is not declared"))?;
    let global = compiled.module.declare_data_in_func(data_id, builder.func);
    let ptr = builder.ins().global_value(cl::I64, global);
    builder.def_var(variables[dst.0 as usize], ptr);
    Ok(())
}
pub(crate) fn emit_copy(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

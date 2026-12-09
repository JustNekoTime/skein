//! Lowering of conversion and formatting instructions.

use super::*;

pub(crate) fn emit_int_to_str(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.int_to_str_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_int_to_str_fmt(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    base: &u32,
    width: &u32,
    uppercase: &bool,
) -> Result<(), CodegenError> {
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
    Ok(())
}
pub(crate) fn emit_int_to_float(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let value = builder.ins().fcvt_from_sint(cl::F64, value);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_float_to_int(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let value = builder.ins().fcvt_to_sint(cl::I64, value);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bool_to_int(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let value = builder.ins().uextend(cl::I64, value);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_fmt_fixed(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    value: &pl_ir::Reg,
    digits: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[value.0 as usize]);
    let digits = builder.use_var(variables[digits.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.fmt_fixed_id, builder.func);
    let call = builder.ins().call(callee, &[value, digits]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_parse_float(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.parse_float_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_parse_int(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.parse_int_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_bool_to_str(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let value = builder.ins().uextend(cl::I64, value);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.bool_to_str_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_char_to_str(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.char_to_str_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_float_to_str(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.float_to_str_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

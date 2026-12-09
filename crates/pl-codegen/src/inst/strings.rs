//! Lowering of string instructions.

use super::*;

pub(crate) fn emit_str_concat(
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
pub(crate) fn emit_str_eq(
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
pub(crate) fn emit_str_len(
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
pub(crate) fn emit_str_bytes(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_cmp(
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
        .declare_func_in_func(compiled.str_cmp_id, builder.func);
    let call = builder.ins().call(callee, &[lhs, rhs]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_chars(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_chars_id, builder.func);
    let call = builder.ins().call(callee, &[src]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_find(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    start: &pl_ir::Reg,
    needle: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let start = builder.use_var(variables[start.0 as usize]);
    let needle = builder.use_var(variables[needle.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_find_id, builder.func);
    let call = builder.ins().call(callee, &[src, start, needle]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_join(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    list: &pl_ir::Reg,
    separator: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let list = builder.use_var(variables[list.0 as usize]);
    let separator = builder.use_var(variables[separator.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_join_id, builder.func);
    let call = builder.ins().call(callee, &[list, separator]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_starts_with(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    text: &pl_ir::Reg,
    pattern: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let text = builder.use_var(variables[text.0 as usize]);
    let pattern = builder.use_var(variables[pattern.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_starts_id, builder.func);
    let call = builder.ins().call(callee, &[text, pattern]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_ends_with(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    text: &pl_ir::Reg,
    pattern: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let text = builder.use_var(variables[text.0 as usize]);
    let pattern = builder.use_var(variables[pattern.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_ends_id, builder.func);
    let call = builder.ins().call(callee, &[text, pattern]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_trim(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_trim_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_split_whitespace(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    text: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let text = builder.use_var(variables[text.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_split_whitespace_id, builder.func);
    let call = builder.ins().call(callee, &[text]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_split(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    text: &pl_ir::Reg,
    separator: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let text = builder.use_var(variables[text.0 as usize]);
    let separator = builder.use_var(variables[separator.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_split_id, builder.func);
    let call = builder.ins().call(callee, &[text, separator]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_replace(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    text: &pl_ir::Reg,
    from: &pl_ir::Reg,
    to: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let text = builder.use_var(variables[text.0 as usize]);
    let from = builder.use_var(variables[from.0 as usize]);
    let to = builder.use_var(variables[to.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.str_replace_id, builder.func);
    let call = builder.ins().call(callee, &[text, from, to]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_str_slice(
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
        .declare_func_in_func(compiled.str_slice_id, builder.func);
    let call = builder.ins().call(callee, &[value, start, end]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

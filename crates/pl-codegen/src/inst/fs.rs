//! Lowering of file system and environment instructions.

use super::*;

pub(crate) fn emit_read_file(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    path: &pl_ir::Reg,
) -> Result<(), CodegenError> {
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
        builder,
        compiled,
        value,
        MAX_FILE_BYTES,
        "read_file limit exceeded",
    )?;
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_write_file(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    path: &pl_ir::Reg,
    content: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let path = builder.use_var(variables[path.0 as usize]);
    let content = builder.use_var(variables[content.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.write_file_id, builder.func);
    builder.ins().call(callee, &[path, content]);
    Ok(())
}
pub(crate) fn emit_file_exists(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    path: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let path = builder.use_var(variables[path.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.file_exists_id, builder.func);
    let call = builder.ins().call(callee, &[path]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_env_get(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    name: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let name = builder.use_var(variables[name.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.env_get_id, builder.func);
    let call = builder.ins().call(callee, &[name]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

pub(crate) fn emit_append_file(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    path: &pl_ir::Reg,
    content: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let path = builder.use_var(variables[path.0 as usize]);
    let content = builder.use_var(variables[content.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.append_file_id, builder.func);
    builder.ins().call(callee, &[path, content]);
    Ok(())
}

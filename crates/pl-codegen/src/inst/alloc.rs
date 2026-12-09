//! Lowering of allocation and free instructions.

use super::*;

pub(crate) fn emit_alloc_shared(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    size: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let size = builder.use_var(variables[size.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.arena_alloc_id, builder.func);
    let call = builder.ins().call(callee, &[size]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_arena_str_clone(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.arena_clone_str_id, builder.func);
    let call = builder.ins().call(callee, &[src]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_free(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    ptr: &pl_ir::Reg,
    size: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let ptr = builder.use_var(variables[ptr.0 as usize]);
    let size = builder.use_var(variables[size.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.free_id, builder.func);
    builder.ins().call(callee, &[ptr, size]);
    Ok(())
}
pub(crate) fn emit_arena_free(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    ptr: &pl_ir::Reg,
    size: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let ptr = builder.use_var(variables[ptr.0 as usize]);
    let size = builder.use_var(variables[size.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.arena_free_id, builder.func);
    builder.ins().call(callee, &[ptr, size]);
    Ok(())
}
pub(crate) fn emit_alloc_heap(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    size: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let size = builder.use_var(variables[size.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.alloc_id, builder.func);
    let call = builder.ins().call(callee, &[size]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_heap_str_clone(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.heap_clone_str_id, builder.func);
    let call = builder.ins().call(callee, &[src]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

//! Lowering of TCP socket instructions.

use super::*;

pub(crate) fn emit_tcp_listen(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    addr: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let addr = builder.use_var(variables[addr.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_listen_id, builder.func);
    let call = builder.ins().call(callee, &[addr]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_tcp_accept(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    listener: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let listener = builder.use_var(variables[listener.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_accept_id, builder.func);
    let call = builder.ins().call(callee, &[listener]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_tcp_read(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    stream: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let stream = builder.use_var(variables[stream.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_read_id, builder.func);
    let call = builder.ins().call(callee, &[stream]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_tcp_read_line(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    stream: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let stream = builder.use_var(variables[stream.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_read_line_id, builder.func);
    let call = builder.ins().call(callee, &[stream]);
    let value = builder.inst_results(call)[0];
    // Same ceiling as the interpreter, so an endless line is an error
    // in both backends instead of an ever-growing allocation.
    emit_len_guard(
        builder,
        compiled,
        value,
        MAX_TCP_LINE_BYTES,
        "tcp_read_line limit exceeded",
    )?;
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_tcp_write(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    stream: &pl_ir::Reg,
    data: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let stream = builder.use_var(variables[stream.0 as usize]);
    let data = builder.use_var(variables[data.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_write_id, builder.func);
    builder.ins().call(callee, &[stream, data]);
    Ok(())
}
pub(crate) fn emit_tcp_local_addr(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    listener: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let listener = builder.use_var(variables[listener.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_local_addr_id, builder.func);
    let call = builder.ins().call(callee, &[listener]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_tcp_close(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    handle: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_close_id, builder.func);
    builder.ins().call(callee, &[handle]);
    Ok(())
}
pub(crate) fn emit_tcp_nonblocking(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    handle: &pl_ir::Reg,
    flag: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let handle = builder.use_var(variables[handle.0 as usize]);
    let mut flag = builder.use_var(variables[flag.0 as usize]);
    flag = builder.ins().uextend(cl::I64, flag);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_nonblocking_id, builder.func);
    builder.ins().call(callee, &[handle, flag]);
    Ok(())
}
pub(crate) fn emit_tcp_accept_opt(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    listener: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let listener = builder.use_var(variables[listener.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_accept_opt_id, builder.func);
    let call = builder.ins().call(callee, &[listener]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_tcp_read_opt(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    stream: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let stream = builder.use_var(variables[stream.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.tcp_read_opt_id, builder.func);
    let call = builder.ins().call(callee, &[stream]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

//! Lowering of task instructions.

use super::*;

pub(crate) fn emit_spawn_begin(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let callee = compiled
        .module
        .declare_func_in_func(compiled.spawn_begin_id, builder.func);
    let call = builder.ins().call(callee, &[]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_task_pid(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    task: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let task = builder.use_var(variables[task.0 as usize]);
    let value = builder.ins().load(cl::I64, MemFlags::new(), task, 0);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_task_self(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    task: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let task = builder.use_var(variables[task.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.task_self_id, builder.func);
    builder.ins().call(callee, &[task]);
    Ok(())
}
pub(crate) fn emit_task_return(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    task: &pl_ir::Reg,
    value: &Option<pl_ir::Reg>,
    ty: &Type,
) -> Result<(), CodegenError> {
    let task = builder.use_var(variables[task.0 as usize]);
    let raw = match value {
        Some(reg) => {
            let value = builder.use_var(variables[reg.0 as usize]);
            match ty {
                Type::Bool => builder.ins().uextend(cl::I64, value),
                Type::Float => builder.ins().bitcast(cl::I64, MemFlags::new(), value),
                _ => value,
            }
        }
        None => builder.ins().iconst(cl::I64, 0),
    };
    let kind = match ty {
        Type::Unit => 0,
        Type::Int | Type::Bool | Type::Char | Type::Ref(_) | Type::Function(_) => 1,
        Type::Float => 2,
        Type::Str
        | Type::Bytes
        | Type::List(_)
        | Type::NestedList(_)
        | Type::Record(_)
        | Type::Adt(_) => 3,
    };
    let kind = builder.ins().iconst(cl::I64, kind);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.task_return_id, builder.func);
    builder.ins().call(callee, &[task, raw, kind]);
    Ok(())
}
pub(crate) fn emit_await(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &Option<pl_ir::Reg>,
    task: &pl_ir::Reg,
    ty: &Type,
) -> Result<(), CodegenError> {
    let task = builder.use_var(variables[task.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.task_await_id, builder.func);
    let call = builder.ins().call(callee, &[task]);
    if let Some(dst) = dst {
        let value = builder.inst_results(call)[0];
        let value = match ty {
            Type::Float => builder.ins().bitcast(cl::F64, MemFlags::new(), value),
            Type::Bool => builder.ins().ireduce(cl::I8, value),
            _ => value,
        };
        builder.def_var(variables[dst.0 as usize], value);
    }
    Ok(())
}
pub(crate) fn emit_task_cancel(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    task: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let task = builder.use_var(variables[task.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.task_cancel_id, builder.func);
    builder.ins().call(callee, &[task]);
    Ok(())
}
pub(crate) fn emit_task_release(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    task: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let task = builder.use_var(variables[task.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.task_release_id, builder.func);
    builder.ins().call(callee, &[task]);
    Ok(())
}
pub(crate) fn emit_chan_send(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    chan: &pl_ir::Reg,
    value: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let chan = builder.use_var(variables[chan.0 as usize]);
    let value = builder.use_var(variables[value.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.chan_send_id, builder.func);
    builder.ins().call(callee, &[chan, value]);
    Ok(())
}
pub(crate) fn emit_chan_recv(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    chan: &pl_ir::Reg,
    elem: &ElemType,
) -> Result<(), CodegenError> {
    let chan = builder.use_var(variables[chan.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.chan_recv_id, builder.func);
    let call = builder.ins().call(callee, &[chan]);
    let raw = builder.inst_results(call)[0];
    let _ = elem;
    builder.def_var(variables[dst.0 as usize], raw);
    Ok(())
}

//! Lowering of OS and process instructions.

use super::*;

pub(crate) fn emit_sleep(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    millis: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let millis = builder.use_var(variables[millis.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.sleep_id, builder.func);
    builder.ins().call(callee, &[millis]);
    Ok(())
}
pub(crate) fn emit_raise(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    signal: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let signal = builder.use_var(variables[signal.0 as usize]);
    // Parity with the interpreter: SIGKILL and SIGSTOP cannot be caught,
    // so raising them takes down (or freezes) the whole process, and a
    // number outside 1..=SIGRTMAX is not a signal at all.
    let one = builder.ins().iconst(cl::I64, 1);
    let max = builder.ins().iconst(cl::I64, MAX_SIGNAL);
    let kill = builder.ins().iconst(cl::I64, 9);
    let stop = builder.ins().iconst(cl::I64, 19);
    let too_small = builder.ins().icmp(IntCC::SignedLessThan, signal, one);
    let too_large = builder.ins().icmp(IntCC::SignedGreaterThan, signal, max);
    let is_kill = builder.ins().icmp(IntCC::Equal, signal, kill);
    let is_stop = builder.ins().icmp(IntCC::Equal, signal, stop);
    let bad = builder.ins().bor(too_small, too_large);
    let bad = builder.ins().bor(bad, is_kill);
    let bad = builder.ins().bor(bad, is_stop);
    emit_guard(
        builder,
        compiled,
        bad,
        "os_raise refuses an uncatchable signal",
    )?;
    let callee = compiled
        .module
        .declare_func_in_func(compiled.raise_id, builder.func);
    builder.ins().call(callee, &[signal]);
    Ok(())
}
pub(crate) fn emit_panic(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    reg: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[reg.0 as usize]);
    let panic = compiled
        .module
        .declare_func_in_func(compiled.panic_id, builder.func);
    builder.ins().call(panic, &[value]);
    Ok(())
}
pub(crate) fn emit_exit(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    reg: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[reg.0 as usize]);
    let exit = compiled
        .module
        .declare_func_in_func(compiled.exit_id, builder.func);
    builder.ins().call(exit, &[value]);
    Ok(())
}

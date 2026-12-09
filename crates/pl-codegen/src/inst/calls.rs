//! Lowering of call instructions.

use super::*;

pub(crate) fn emit_func_addr(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    function: &str,
) -> Result<(), CodegenError> {
    let id = *compiled
        .func_ids
        .get(function)
        .ok_or_else(|| CodegenError::new(format!("unknown function `{function}` in IR")))?;
    let callee = compiled.module.declare_func_in_func(id, builder.func);
    let addr = builder.ins().func_addr(cl::I64, callee);
    builder.def_var(variables[dst.0 as usize], addr);
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_call_indirect(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &Option<pl_ir::Reg>,
    callee: &pl_ir::Reg,
    params: &[Type],
    ret: &Type,
    args: &[pl_ir::Reg],
) -> Result<(), CodegenError> {
    let callee = builder.use_var(variables[callee.0 as usize]);
    let args: Vec<Value> = args
        .iter()
        .map(|reg| builder.use_var(variables[reg.0 as usize]))
        .collect();
    let sig = signature(params, *ret);
    let sig = builder.import_signature(sig);
    let call = builder.ins().call_indirect(sig, callee, &args);
    if let Some(dst) = dst {
        let result = builder
            .inst_results(call)
            .first()
            .copied()
            .ok_or_else(|| CodegenError::new("indirect function did not return a value"))?;
        builder.def_var(variables[dst.0 as usize], result);
    }
    Ok(())
}
pub(crate) fn emit_call(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &Option<pl_ir::Reg>,
    name: &str,
    args: &[pl_ir::Reg],
) -> Result<(), CodegenError> {
    let args: Vec<Value> = args
        .iter()
        .map(|reg| builder.use_var(variables[reg.0 as usize]))
        .collect();
    let callee = if name == "pl_println_int" {
        compiled
            .module
            .declare_func_in_func(compiled.print_int_id, builder.func)
    } else if name == "pl_read_stdin" {
        compiled
            .module
            .declare_func_in_func(compiled.read_stdin_id, builder.func)
    } else {
        let id = *compiled
            .func_ids
            .get(name)
            .ok_or_else(|| CodegenError::new(format!("unknown function `{name}` in IR")))?;
        compiled.module.declare_func_in_func(id, builder.func)
    };
    let call = builder.ins().call(callee, &args);
    if let Some(dst) = dst {
        let result = builder
            .inst_results(call)
            .first()
            .copied()
            .ok_or_else(|| CodegenError::new("function did not return a value"))?;
        if name == "pl_read_stdin" {
            // Parity with `read_stdin_bytes`, same caveat as `read_file`.
            emit_len_guard(
                builder,
                compiled,
                result,
                MAX_FILE_BYTES,
                "read_stdin_bytes limit exceeded",
            )?;
        }
        builder.def_var(variables[dst.0 as usize], result);
    }
    Ok(())
}

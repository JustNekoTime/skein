//! Lowering of print instructions.

use super::*;

pub(crate) fn emit_print_str(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    text: &str,
) -> Result<(), CodegenError> {
    let data_id = *compiled
        .data_ids
        .get(text)
        .ok_or_else(|| CodegenError::new("string is not declared"))?;
    let global = compiled.module.declare_data_in_func(data_id, builder.func);
    let ptr = builder.ins().global_value(cl::I64, global);
    let ptr = builder.ins().iadd_imm(ptr, 8);
    let len = builder.ins().iconst(cl::I64, text.len() as i64);
    let print = compiled
        .module
        .declare_func_in_func(compiled.print_id, builder.func);
    builder.ins().call(print, &[ptr, len]);
    Ok(())
}
pub(crate) fn emit_print_str_value(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    reg: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[reg.0 as usize]);
    let print = compiled
        .module
        .declare_func_in_func(compiled.println_str_id, builder.func);
    builder.ins().call(print, &[value]);
    Ok(())
}
pub(crate) fn emit_print_value(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    reg: &pl_ir::Reg,
    ty: &Type,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[reg.0 as usize]);
    let id = match ty {
        Type::Int => compiled.int_to_str_id,
        Type::Float => compiled.float_to_str_id,
        Type::Bool => compiled.bool_to_str_id,
        Type::Str => compiled.str_len_id,
        Type::Char => compiled.char_to_str_id,
        Type::Bytes => compiled.bytes_display_id,
        _ => unreachable!("print type"),
    };
    let value = if *ty == Type::Str {
        value
    } else {
        let value = if *ty == Type::Bool {
            builder.ins().uextend(cl::I64, value)
        } else {
            value
        };
        let callee = compiled.module.declare_func_in_func(id, builder.func);
        let call = builder.ins().call(callee, &[value]);
        builder.inst_results(call)[0]
    };
    let len = builder.ins().load(cl::I64, MemFlags::new(), value, 0);
    let ptr = builder.ins().iadd_imm(value, 8);
    let print = compiled
        .module
        .declare_func_in_func(compiled.print_id, builder.func);
    builder.ins().call(print, &[ptr, len]);
    Ok(())
}
pub(crate) fn emit_print_int(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    reg: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[reg.0 as usize]);
    let print = compiled
        .module
        .declare_func_in_func(compiled.print_int_id, builder.func);
    builder.ins().call(print, &[value]);
    Ok(())
}
pub(crate) fn emit_print_char(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    reg: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[reg.0 as usize]);
    let print = compiled
        .module
        .declare_func_in_func(compiled.print_char_id, builder.func);
    builder.ins().call(print, &[value]);
    Ok(())
}
pub(crate) fn emit_print_float(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    reg: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[reg.0 as usize]);
    let print = compiled
        .module
        .declare_func_in_func(compiled.print_float_id, builder.func);
    builder.ins().call(print, &[value]);
    Ok(())
}
pub(crate) fn emit_print_bytes(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    reg: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[reg.0 as usize]);
    let print = compiled
        .module
        .declare_func_in_func(compiled.println_bytes_id, builder.func);
    builder.ins().call(print, &[value]);
    Ok(())
}

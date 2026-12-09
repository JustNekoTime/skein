//! Lowering of ELF inspection instructions.

use super::*;

pub(crate) fn emit_elf_section(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    data: &pl_ir::Reg,
    name: &pl_ir::Reg,
    field: &u8,
) -> Result<(), CodegenError> {
    let data = builder.use_var(variables[data.0 as usize]);
    let name = builder.use_var(variables[name.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.elf_section_id, builder.func);
    let call = builder.ins().call(callee, &[data, name]);
    let result = builder.inst_results(call)[0];
    let value = builder
        .ins()
        .load(cl::I64, MemFlags::new(), result, i32::from(*field) * 8);
    let value = if *field == 0 {
        builder.ins().ireduce(cl::I8, value)
    } else {
        value
    };
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_elf_is_valid(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.elf_is_valid_id, builder.func);
    let call = builder.ins().call(callee, &[value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

//! Lowering of control flow instructions.

use super::*;
use cranelift_codegen::ir::Block;

pub(crate) fn emit_jump(
    builder: &mut FunctionBuilder,
    blocks: &HashMap<u32, Block>,
    label: &pl_ir::Label,
    filled: &mut bool,
) -> Result<(), CodegenError> {
    let block = *blocks
        .get(&label.0)
        .ok_or_else(|| CodegenError::new("branch to an unknown label"))?;
    builder.ins().jump(block, &[]);
    *filled = true;
    Ok(())
}
pub(crate) fn emit_br_if(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    blocks: &HashMap<u32, Block>,
    cond: &pl_ir::Reg,
    then_label: &pl_ir::Label,
    else_label: &pl_ir::Label,
    filled: &mut bool,
) -> Result<(), CodegenError> {
    let cond = builder.use_var(variables[cond.0 as usize]);
    let then_block = *blocks
        .get(&then_label.0)
        .ok_or_else(|| CodegenError::new("no then label"))?;
    let else_block = *blocks
        .get(&else_label.0)
        .ok_or_else(|| CodegenError::new("no else label"))?;
    builder.ins().brif(cond, then_block, &[], else_block, &[]);
    *filled = true;
    Ok(())
}
pub(crate) fn emit_return(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    value: &Option<pl_ir::Reg>,
    filled: &mut bool,
) -> Result<(), CodegenError> {
    let value = match value {
        Some(reg) => builder.use_var(variables[reg.0 as usize]),
        None => builder.ins().iconst(cl::I64, 0),
    };
    let trace_leave = compiled
        .module
        .declare_func_in_func(compiled.trace_leave_id, builder.func);
    builder.ins().call(trace_leave, &[]);
    builder.ins().return_(&[value]);
    *filled = true;
    Ok(())
}

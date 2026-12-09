//! Lowering of arithmetic instructions.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_binary_op(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    function: &pl_ir::Function,
    dst: &pl_ir::Reg,
    op: &BinaryOp,
    lhs: &pl_ir::Reg,
    rhs: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let left = builder.use_var(variables[lhs.0 as usize]);
    let right = builder.use_var(variables[rhs.0 as usize]);
    let ty = function
        .reg_type(*dst)
        .ok_or_else(|| CodegenError::new("register type is unknown"))?;
    let operand_ty = function.reg_type(*lhs).unwrap_or(ty);
    if ty == Type::Int
        && matches!(
            op,
            BinaryOp::Add
                | BinaryOp::Sub
                | BinaryOp::Mul
                | BinaryOp::Div
                | BinaryOp::Mod
                | BinaryOp::Shl
                | BinaryOp::Shr
        )
    {
        let ok = builder.create_block();
        let panic = builder.create_block();
        let end = builder.create_block();
        let (condition, precomputed, message, trap) = match op {
            BinaryOp::Add => {
                let (value, overflow) = builder.ins().sadd_overflow(left, right);
                (
                    overflow,
                    Some(value),
                    "integer overflow",
                    TrapCode::INTEGER_OVERFLOW,
                )
            }
            BinaryOp::Sub => {
                let (value, overflow) = builder.ins().ssub_overflow(left, right);
                (
                    overflow,
                    Some(value),
                    "integer overflow",
                    TrapCode::INTEGER_OVERFLOW,
                )
            }
            BinaryOp::Mul => {
                let (value, overflow) = builder.ins().smul_overflow(left, right);
                (
                    overflow,
                    Some(value),
                    "integer overflow",
                    TrapCode::INTEGER_OVERFLOW,
                )
            }
            BinaryOp::Div | BinaryOp::Mod => {
                let zero = builder.ins().iconst(cl::I64, 0);
                let min = builder.ins().iconst(cl::I64, i64::MIN);
                let neg_one = builder.ins().iconst(cl::I64, -1);
                let is_zero = builder.ins().icmp(IntCC::Equal, right, zero);
                let is_min = builder.ins().icmp(IntCC::Equal, left, min);
                let is_neg_one = builder.ins().icmp(IntCC::Equal, right, neg_one);
                let is_overflow = builder.ins().band(is_min, is_neg_one);
                let bad = builder.ins().bor(is_zero, is_overflow);
                (
                    bad,
                    None,
                    "division by zero or overflow",
                    TrapCode::INTEGER_DIVISION_BY_ZERO,
                )
            }
            BinaryOp::Shl | BinaryOp::Shr => {
                let limit = builder.ins().iconst(cl::I64, 64);
                let out_of_range =
                    builder
                        .ins()
                        .icmp(IntCC::UnsignedGreaterThanOrEqual, right, limit);
                (
                    out_of_range,
                    None,
                    "shift out of range",
                    TrapCode::INTEGER_OVERFLOW,
                )
            }
            _ => unreachable!(),
        };
        builder.ins().brif(condition, panic, &[], ok, &[]);
        builder.switch_to_block(panic);
        let data_id = *compiled
            .data_ids
            .get(message)
            .ok_or_else(|| CodegenError::new(format!("no string for {message}")))?;
        let global = compiled.module.declare_data_in_func(data_id, builder.func);
        let message_value = builder.ins().global_value(cl::I64, global);
        let panic_fn = compiled
            .module
            .declare_func_in_func(compiled.panic_id, builder.func);
        builder.ins().call(panic_fn, &[message_value]);
        builder.ins().trap(trap);
        builder.switch_to_block(ok);
        let value = match precomputed {
            Some(value) => value,
            None => emit_binary(builder, *op, operand_ty, left, right),
        };
        builder.def_var(variables[dst.0 as usize], value);
        builder.ins().jump(end, &[]);
        builder.switch_to_block(end);
    } else {
        let value = emit_binary(builder, *op, operand_ty, left, right);
        builder.def_var(variables[dst.0 as usize], value);
    }
    Ok(())
}
pub(crate) fn emit_unary(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    function: &pl_ir::Function,
    dst: &pl_ir::Reg,
    op: &UnaryOp,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let value = match op {
        UnaryOp::Neg => {
            if function
                .reg_type(pl_ir::Reg(dst.0))
                .is_some_and(|ty| ty == Type::Float)
            {
                builder.ins().fneg(value)
            } else {
                builder.ins().ineg(value)
            }
        }
        UnaryOp::Not => {
            let one = builder.ins().iconst(cl::I8, 1);
            builder.ins().bxor(value, one)
        }
    };
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_float_abs(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let value = builder.use_var(variables[src.0 as usize]);
    let value = builder.ins().fabs(value);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

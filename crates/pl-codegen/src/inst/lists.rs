//! Lowering of list instructions.

use super::*;

pub(crate) fn emit_list_reverse(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.list_reverse_id, builder.func);
    let call = builder.ins().call(callee, &[src]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_take(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    inst: &Inst,
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    count: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let count = builder.use_var(variables[count.0 as usize]);
    let id = if matches!(inst, Inst::ListTake { .. }) {
        compiled.list_take_id
    } else {
        compiled.list_drop_id
    };
    let callee = compiled.module.declare_func_in_func(id, builder.func);
    let call = builder.ins().call(callee, &[src, count]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_push(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    list: &pl_ir::Reg,
    value: &pl_ir::Reg,
    elem: &ElemType,
) -> Result<(), CodegenError> {
    let list = builder.use_var(variables[list.0 as usize]);
    let mut value = builder.use_var(variables[value.0 as usize]);
    if *elem == ElemType::Bool {
        value = builder.ins().uextend(cl::I64, value);
    } else if *elem == ElemType::Float {
        value = builder.ins().bitcast(cl::I64, MemFlags::new(), value);
    }
    let callee = compiled
        .module
        .declare_func_in_func(compiled.list_push_id, builder.func);
    let call = builder.ins().call(callee, &[list, value]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_range(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    start: &pl_ir::Reg,
    end: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let start = builder.use_var(variables[start.0 as usize]);
    let end = builder.use_var(variables[end.0 as usize]);
    // Parity with the interpreter: `range(0, i64::MAX)` is an allocation
    // that either fails or takes the machine down. Checked before the
    // stub allocates.
    let (count, overflow) = builder.ins().ssub_overflow(end, start);
    let limit = builder.ins().iconst(cl::I64, MAX_RANGE_ITEMS);
    let too_many = builder.ins().icmp(IntCC::SignedGreaterThan, count, limit);
    let bad = builder.ins().bor(overflow, too_many);
    emit_guard(builder, compiled, bad, "range limit exceeded")?;
    let callee = compiled
        .module
        .declare_func_in_func(compiled.list_range_id, builder.func);
    let call = builder.ins().call(callee, &[start, end]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_sum(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    inst: &Inst,
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let src = builder.use_var(variables[src.0 as usize]);
    let id = if matches!(inst, Inst::ListSumInt { .. }) {
        compiled.list_sum_int_id
    } else {
        compiled.list_sum_float_id
    };
    let callee = compiled.module.declare_func_in_func(id, builder.func);
    let call = builder.ins().call(callee, &[src]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_make(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    elem: &ElemType,
    elems: &[pl_ir::Reg],
) -> Result<(), CodegenError> {
    let size = builder.ins().iconst(cl::I64, 8 + (elems.len() as i64) * 8);
    let alloc = compiled
        .module
        .declare_func_in_func(compiled.alloc_id, builder.func);
    let call = builder.ins().call(alloc, &[size]);
    let ptr = builder.inst_results(call)[0];
    let len = builder.ins().iconst(cl::I64, elems.len() as i64);
    builder.ins().store(MemFlags::new(), len, ptr, 0);
    for (index, reg) in elems.iter().enumerate() {
        let mut value = builder.use_var(variables[reg.0 as usize]);
        if *elem == ElemType::Bool {
            value = builder.ins().uextend(cl::I64, value);
        }
        builder
            .ins()
            .store(MemFlags::new(), value, ptr, 8 + (index as i32) * 8);
    }
    builder.def_var(variables[dst.0 as usize], ptr);
    Ok(())
}
pub(crate) fn emit_list_len(
    builder: &mut FunctionBuilder,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let ptr = builder.use_var(variables[src.0 as usize]);
    let value = builder.ins().load(cl::I64, MemFlags::new(), ptr, 0);
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_index(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    list: &pl_ir::Reg,
    index: &pl_ir::Reg,
    elem: &ElemType,
) -> Result<(), CodegenError> {
    let list = builder.use_var(variables[list.0 as usize]);
    let index = builder.use_var(variables[index.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.list_get_id, builder.func);
    let call = builder.ins().call(callee, &[list, index]);
    let mut value = builder.inst_results(call)[0];
    if *elem == ElemType::Bool {
        value = builder.ins().ireduce(cl::I8, value);
    } else if *elem == ElemType::Float {
        value = builder.ins().bitcast(cl::F64, MemFlags::new(), value);
    }
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_index_safe(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    list: &pl_ir::Reg,
    index: &pl_ir::Reg,
    elem: &ElemType,
) -> Result<(), CodegenError> {
    let list = builder.use_var(variables[list.0 as usize]);
    let index = builder.use_var(variables[index.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.list_get_safe_id, builder.func);
    let call = builder.ins().call(callee, &[list, index]);
    let mut value = builder.inst_results(call)[0];
    if *elem == ElemType::Bool {
        value = builder.ins().ireduce(cl::I8, value);
    } else if *elem == ElemType::Float {
        value = builder.ins().bitcast(cl::F64, MemFlags::new(), value);
    }
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_concat(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    lhs: &pl_ir::Reg,
    rhs: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let lhs = builder.use_var(variables[lhs.0 as usize]);
    let rhs = builder.use_var(variables[rhs.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.list_concat_id, builder.func);
    let call = builder.ins().call(callee, &[lhs, rhs]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}
pub(crate) fn emit_list_slice(
    builder: &mut FunctionBuilder,
    compiled: &mut CompiledModule,
    variables: &[Variable],
    dst: &pl_ir::Reg,
    src: &pl_ir::Reg,
    start: &pl_ir::Reg,
) -> Result<(), CodegenError> {
    let list = builder.use_var(variables[src.0 as usize]);
    let start = builder.use_var(variables[start.0 as usize]);
    let callee = compiled
        .module
        .declare_func_in_func(compiled.list_slice_id, builder.func);
    let call = builder.ins().call(callee, &[list, start]);
    let value = builder.inst_results(call)[0];
    builder.def_var(variables[dst.0 as usize], value);
    Ok(())
}

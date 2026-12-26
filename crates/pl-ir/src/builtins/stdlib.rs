//! Native lowering for the remaining `pl-ir` stdlib builtins.

use super::*;

impl<'a> FunctionLowerer<'a> {
    pub(crate) fn lower_stdlib_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        if self.signatures.contains_key(name) {
            return Ok(None);
        }
        let arity = |count: usize| {
            if args.len() != count {
                Err(LowerError::new(
                    format!("{name} expects {count} arguments, got {}", args.len()),
                    span,
                ))
            } else {
                Ok(())
            }
        };
        match name {
            "head" | "last" => {
                arity(1)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                let borrowed = self.borrowed_regs.contains(&list);
                let index = if name == "head" {
                    let reg = self.alloc_reg(Type::Int);
                    self.emit(Inst::ConstInt { dst: reg, value: 0 });
                    reg
                } else {
                    let len = self.alloc_reg(Type::Int);
                    self.emit(Inst::ListLen {
                        dst: len,
                        src: list,
                    });
                    let one = self.alloc_reg(Type::Int);
                    self.emit(Inst::ConstInt { dst: one, value: 1 });
                    let index = self.alloc_reg(Type::Int);
                    self.emit(Inst::Binary {
                        dst: index,
                        op: BinaryOp::Sub,
                        lhs: len,
                        rhs: one,
                    });
                    index
                };
                let ty = elem.ty();
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListIndex {
                    dst,
                    list,
                    index,
                    elem,
                });
                if borrowed {
                    let value = Value::scalar(ty, dst);
                    let value = if Self::owns_memory(ty) {
                        self.deep_copy_to_heap(value, 0, span)?
                    } else {
                        value
                    };
                    self.claim_value(value);
                    return Ok(Some(value));
                }
                if name == "head" {
                    let one = self.const_int(1);
                    self.free_list_dropped(list, elem, one, false)?;
                } else {
                    self.free_list_dropped(list, elem, index, true)?;
                }
                self.shallow_free_list(list)?;
                let value = Value::scalar(ty, dst);
                self.claim_value(value);
                Ok(Some(value))
            }
            "reverse" => {
                arity(1)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                let borrowed = self.borrowed_regs.contains(&list);
                let ty = Type::List(elem);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListReverse { dst, src: list });
                let value = Value::scalar(ty, dst);
                if borrowed {
                    let copied = self.deep_copy_to_heap(value, 0, span)?;
                    self.shallow_free_list(dst)?;
                    return Ok(Some(copied));
                }
                self.shallow_free_list(list)?;
                Ok(Some(value))
            }
            "take" | "drop" => {
                arity(2)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                let borrowed = self.borrowed_regs.contains(&list);
                let count = self.lower_expr(&args[1])?;
                if count.ty != Type::Int {
                    return Err(LowerError::new(
                        format!("{name} expects Int"),
                        args[1].span(),
                    ));
                }
                let Some(count) = count.reg else {
                    return Err(LowerError::new("counter has no register", args[1].span()));
                };
                let ty = Type::List(elem);
                let dst = self.alloc_reg(ty);
                if name == "take" {
                    self.emit(Inst::ListTake {
                        dst,
                        src: list,
                        count,
                    });
                } else {
                    self.emit(Inst::ListDrop {
                        dst,
                        src: list,
                        count,
                    });
                }
                let value = Value::scalar(ty, dst);
                if borrowed {
                    let copied = self.deep_copy_to_heap(value, 0, span)?;
                    self.shallow_free_list(dst)?;
                    return Ok(Some(copied));
                }
                if name == "take" {
                    self.free_list_dropped(list, elem, count, false)?;
                } else {
                    self.free_list_dropped(list, elem, count, true)?;
                }
                self.shallow_free_list(list)?;
                Ok(Some(value))
            }
            "push" => {
                arity(2)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                let borrowed = self.borrowed_regs.contains(&list);
                let value = self.lower_expr(&args[1])?;
                let value_elem = self.elem_type(value.ty, args[1].span())?;
                if !self.elem_compatible(elem, value_elem) {
                    return Err(LowerError::new(
                        format!("push expects {}", elem.name()),
                        args[1].span(),
                    ));
                }
                let value = self.aggregate_value_reg(value, Some(&args[1]), args[1].span())?;
                let ty = Type::List(elem);
                // `ListPush` consumes its source list (it may grow it in place
                // or free it after copying). A borrowed source must be copied
                // before the push so the original stays intact.
                let mut source = list;
                if borrowed {
                    let copied =
                        self.deep_copy_to_heap(Value::scalar(ty, list), 0, args[0].span())?;
                    source = copied.reg.ok_or_else(|| {
                        LowerError::new("push copy has no register", args[0].span())
                    })?;
                }
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListPush {
                    dst,
                    list: source,
                    value,
                    elem,
                });
                Ok(Some(Value::scalar(ty, dst)))
            }
            "range" => {
                arity(2)?;
                let start = self.lower_expr(&args[0])?;
                let end = self.lower_expr(&args[1])?;
                if start.ty != Type::Int || end.ty != Type::Int {
                    return Err(LowerError::new("range expects Int and Int", span));
                }
                let (Some(start), Some(end)) = (start.reg, end.reg) else {
                    return Err(LowerError::new("range has no register", span));
                };
                let ty = Type::List(ElemType::Int);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListRange { dst, start, end });
                Ok(Some(Value::scalar(ty, dst)))
            }
            "sum" => {
                arity(1)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                self.restore_direct_args(args);
                let ty = elem.ty();
                let dst = self.alloc_reg(ty);
                match elem {
                    ElemType::Int => self.emit(Inst::ListSumInt { dst, src: list }),
                    ElemType::Float => self.emit(Inst::ListSumFloat { dst, src: list }),
                    _ => {
                        return Err(LowerError::new(
                            format!("sum does not support {}", elem.name()),
                            span,
                        ));
                    }
                }
                self.free_temp_value(Value::scalar(Type::List(elem), list))?;
                Ok(Some(Value::scalar(ty, dst)))
            }
            "odd" | "even" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                if value.ty != Type::Int {
                    return Err(LowerError::new(format!("{name} expects Int"), span));
                }
                let Some(value) = value.reg else {
                    return Err(LowerError::new("Int has no register", span));
                };
                let one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt { dst: one, value: 1 });
                let masked = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: masked,
                    op: BinaryOp::BitAnd,
                    lhs: value,
                    rhs: one,
                });
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst,
                    op: if name == "odd" {
                        BinaryOp::Eq
                    } else {
                        BinaryOp::NotEq
                    },
                    lhs: masked,
                    rhs: one,
                });
                Ok(Some(Value::scalar(Type::Bool, dst)))
            }
            "int" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                self.restore_direct_args(args);
                let dst = self.alloc_reg(Type::Int);
                match value.ty {
                    Type::Int => return Ok(Some(value)),
                    Type::Float => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Float has no register", span));
                        };
                        self.emit(Inst::FloatToInt { dst, src });
                    }
                    Type::Bool => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Bool has no register", span));
                        };
                        self.emit(Inst::BoolToInt { dst, src });
                    }
                    Type::Str => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Str has no register", span));
                        };
                        self.emit(Inst::ParseInt { dst, src });
                    }
                    other => {
                        return Err(LowerError::new(
                            format!("int does not support {}", other.name()),
                            span,
                        ));
                    }
                }
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            "float" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                self.restore_direct_args(args);
                let dst = self.alloc_reg(Type::Float);
                match value.ty {
                    Type::Float => return Ok(Some(value)),
                    Type::Int => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Int has no register", span));
                        };
                        self.emit(Inst::IntToFloat { dst, src });
                    }
                    Type::Str => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Str has no register", span));
                        };
                        self.emit(Inst::ParseFloat { dst, src });
                    }
                    other => {
                        return Err(LowerError::new(
                            format!("float does not support {}", other.name()),
                            span,
                        ));
                    }
                }
                Ok(Some(Value::scalar(Type::Float, dst)))
            }
            "str" | "show" => {
                arity(1)?;
                let source = self.lower_expr(&args[0])?;
                let is_str = source.ty == Type::Str;
                let value = self.lower_show_value(source, span)?;
                self.free_temp_value(source)?;
                if !is_str {
                    self.restore_direct_args(args);
                }
                Ok(Some(value))
            }
            "min" | "max" => {
                arity(2)?;
                let left = self.lower_expr(&args[0])?;
                let right = self.lower_expr(&args[1])?;
                if left.ty != right.ty {
                    return Err(LowerError::new("min/max expect identical types", span));
                }
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("min/max has no register", span));
                };
                let cond = self.alloc_reg(Type::Bool);
                match left.ty {
                    Type::Str => {
                        let cmp = self.alloc_reg(Type::Int);
                        self.emit(Inst::StrCmp { dst: cmp, lhs, rhs });
                        let zero = self.alloc_reg(Type::Int);
                        self.emit(Inst::ConstInt {
                            dst: zero,
                            value: 0,
                        });
                        self.emit(Inst::Binary {
                            dst: cond,
                            op: if name == "min" {
                                BinaryOp::Lt
                            } else {
                                BinaryOp::Gt
                            },
                            lhs: cmp,
                            rhs: zero,
                        });
                    }
                    Type::Int | Type::Float | Type::Char => {
                        self.emit(Inst::Binary {
                            dst: cond,
                            op: if name == "min" {
                                BinaryOp::Lt
                            } else {
                                BinaryOp::Gt
                            },
                            lhs,
                            rhs,
                        });
                    }
                    other => {
                        return Err(LowerError::new(
                            format!("{name} does not support {}", other.name()),
                            span,
                        ));
                    }
                }
                let dst = self.alloc_reg(left.ty);
                let left_label = self.fresh_label();
                let right_label = self.fresh_label();
                let end_label = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond,
                    then_label: left_label,
                    else_label: right_label,
                });
                self.emit(Inst::Label(left_label));
                self.emit(Inst::Copy { dst, src: lhs });
                self.emit(Inst::Jump(end_label));
                self.emit(Inst::Label(right_label));
                self.emit(Inst::Copy { dst, src: rhs });
                self.emit(Inst::Jump(end_label));
                self.emit(Inst::Label(end_label));
                Ok(Some(Value::scalar(left.ty, dst)))
            }
            "abs" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let Some(src) = value.reg else {
                    return Err(LowerError::new("abs has no register", span));
                };
                let dst = self.alloc_reg(value.ty);
                match value.ty {
                    Type::Int => {
                        let zero = self.alloc_reg(Type::Int);
                        self.emit(Inst::ConstInt {
                            dst: zero,
                            value: 0,
                        });
                        let cond = self.alloc_reg(Type::Bool);
                        self.emit(Inst::Binary {
                            dst: cond,
                            op: BinaryOp::Lt,
                            lhs: src,
                            rhs: zero,
                        });
                        let neg_label = self.fresh_label();
                        let pos_label = self.fresh_label();
                        let end_label = self.fresh_label();
                        self.emit(Inst::BrIf {
                            cond,
                            then_label: neg_label,
                            else_label: pos_label,
                        });
                        self.emit(Inst::Label(neg_label));
                        self.emit(Inst::Unary {
                            dst,
                            op: UnaryOp::Neg,
                            src,
                        });
                        self.emit(Inst::Jump(end_label));
                        self.emit(Inst::Label(pos_label));
                        self.emit(Inst::Copy { dst, src });
                        self.emit(Inst::Label(end_label));
                    }
                    Type::Float => {
                        self.emit(Inst::FloatAbs { dst, src });
                    }
                    other => {
                        return Err(LowerError::new(
                            format!("abs does not support {}", other.name()),
                            span,
                        ));
                    }
                }
                Ok(Some(Value::scalar(value.ty, dst)))
            }
            "type_of" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                self.free_temp_value(value)?;
                self.restore_direct_args(args);
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::ConstStr {
                    dst,
                    value: self.type_display_value(value),
                });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "chars" => {
                arity(1)?;
                let value = self.lower_ref_arg(&args[0])?;
                if value.ty != Type::Str {
                    return Err(LowerError::new("chars expects Str", span));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Str has no register", span));
                };
                let ty = Type::List(ElemType::Char);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::StrChars { dst, src });
                Ok(Some(Value::scalar(ty, dst)))
            }
            "join" => {
                arity(2)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                if elem != ElemType::Str {
                    return Err(LowerError::new("join expects [Str]", span));
                }
                let separator = self.lower_expr(&args[1])?;
                if separator.ty != Type::Str {
                    return Err(LowerError::new("join expects a Str separator", span));
                }
                let Some(separator) = separator.reg else {
                    return Err(LowerError::new("separator has no register", span));
                };
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::StrJoin {
                    dst,
                    list,
                    separator,
                });
                self.free_temp_value(Value::scalar(Type::List(ElemType::Str), list))?;
                self.restore_direct_args(args);
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            _ => Ok(None),
        }
    }
}

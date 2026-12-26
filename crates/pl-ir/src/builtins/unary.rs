//! Native lowering for the unary builtin values.
//!
//! `len`, `reverse`, `head`, `last`, `sum`, `odd`/`even`, `str`/`show`, `int`,
//! `float` and `type_of`, all of which take one already-lowered value. They live
//! apart from `lower_expr` so the dispatch there stays readable; they are still
//! methods on `FunctionLowerer`.

use super::*;

impl<'a> FunctionLowerer<'a> {
    pub(crate) fn lower_unary_builtin_value(
        &mut self,
        name: &str,
        value: Value,
        span: Span,
    ) -> Result<Value, LowerError> {
        match name {
            "len" => {
                if matches!(value.ty, Type::Ref { .. }) {
                    let inner = self.deref_value(value, span)?;
                    return self.lower_unary_builtin_value(name, inner, span);
                }
                match value.ty {
                    Type::Str => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Str has no register", span));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::StrLen { dst, src });
                        self.free_temp_value(value)?;
                        Ok(Value::scalar(Type::Int, dst))
                    }
                    Type::Bytes => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Bytes has no register", span));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::BytesLen { dst, src });
                        self.free_temp_value(value)?;
                        Ok(Value::scalar(Type::Int, dst))
                    }
                    Type::List(_) | Type::NestedList(_) => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("list has no register", span));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::ListLen { dst, src });
                        self.free_temp_value(value)?;
                        Ok(Value::scalar(Type::Int, dst))
                    }
                    other => Err(LowerError::new(
                        format!("len does not support {}", other.name()),
                        span,
                    )),
                }
            }
            "reverse" => {
                let Some(elem) = self.list_elem_type(value.ty) else {
                    return Err(LowerError::new("reverse expects a list", span));
                };
                let Some(src) = value.reg else {
                    return Err(LowerError::new("list has no register", span));
                };
                let borrowed = self.borrowed_regs.contains(&src);
                let ty = Type::List(elem);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListReverse { dst, src });
                let result = Value::scalar(ty, dst);
                if borrowed {
                    let copied = self.deep_copy_to_heap(result, 0, span)?;
                    self.shallow_free_list(dst)?;
                    return Ok(copied);
                }
                self.shallow_free_list(src)?;
                Ok(result)
            }
            "head" | "last" => {
                let Some(elem) = self.list_elem_type(value.ty) else {
                    return Err(LowerError::new(format!("{name} expects a list"), span));
                };
                let Some(list) = value.reg else {
                    return Err(LowerError::new("list has no register", span));
                };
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
                    let result = Value::scalar(ty, dst);
                    let result = if Self::owns_memory(ty) {
                        self.deep_copy_to_heap(result, 0, span)?
                    } else {
                        result
                    };
                    self.claim_value(result);
                    return Ok(result);
                }
                if name == "head" {
                    let one = self.const_int(1);
                    self.free_list_dropped(list, elem, one, false)?;
                } else {
                    self.free_list_dropped(list, elem, index, true)?;
                }
                self.shallow_free_list(list)?;
                let result = Value::scalar(ty, dst);
                self.claim_value(result);
                Ok(result)
            }
            "sum" => {
                let Type::List(elem) = value.ty else {
                    return Err(LowerError::new("sum expects a list", span));
                };
                let Some(src) = value.reg else {
                    return Err(LowerError::new("list has no register", span));
                };
                let ty = elem.ty();
                let dst = self.alloc_reg(ty);
                match elem {
                    ElemType::Int => self.emit(Inst::ListSumInt { dst, src }),
                    ElemType::Float => self.emit(Inst::ListSumFloat { dst, src }),
                    _ => {
                        return Err(LowerError::new(
                            format!("sum does not support {}", elem.name()),
                            span,
                        ));
                    }
                }
                self.free_temp_value(value)?;
                Ok(Value::scalar(ty, dst))
            }
            "odd" | "even" => {
                if value.ty != Type::Int {
                    return Err(LowerError::new(format!("{name} expects Int"), span));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Int has no register", span));
                };
                let one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt { dst: one, value: 1 });
                let masked = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: masked,
                    op: BinaryOp::BitAnd,
                    lhs: src,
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
                Ok(Value::scalar(Type::Bool, dst))
            }
            "str" | "show" => {
                let shown = self.lower_show_value(value, span)?;
                self.free_temp_value(value)?;
                Ok(shown)
            }
            "int" => {
                let parsed = self.lower_int_value(value, span)?;
                self.free_temp_value(value)?;
                Ok(parsed)
            }
            "float" => {
                let parsed = self.lower_float_value(value, span)?;
                self.free_temp_value(value)?;
                Ok(parsed)
            }
            "type_of" => {
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::ConstStr {
                    dst,
                    value: self.type_display_value(value),
                });
                self.free_temp_value(value)?;
                Ok(Value::scalar(Type::Str, dst))
            }
            _ => Err(LowerError::new(
                format!("pipeline: {name} is not yet supported"),
                span,
            )),
        }
    }
}

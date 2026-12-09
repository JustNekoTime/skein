//! Native lowering for the handle builtins.
//!
//! `Shared`, `Mutex` and `RwLock` handles plus the channel operations: each one
//! maps a Skein name onto instructions plus runtime stubs. They live apart from
//! `lower_expr` so the dispatch there stays readable; they are still methods on
//! `FunctionLowerer`.

use super::*;

impl<'a> FunctionLowerer<'a> {
    pub(crate) fn lower_handle_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let result = self.lower_handle_builtin_inner(name, args, span);
        if result.is_ok() {
            self.restore_direct_args(args);
        }
        result
    }

    fn lower_handle_builtin_inner(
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
                    format!("{name} expects {count} arguments"),
                    span,
                ))
            } else {
                Ok(())
            }
        };
        let new_handle = |lowerer: &mut Self,
                          value: Option<Value>,
                          adt_name: &str,
                          kind: u8|
         -> Result<Value, LowerError> {
            let elem = match &value {
                Some(value) => elem_type_from(value.ty, span, lowerer.layouts)?,
                None => ElemType::Int,
            };
            let id = lowerer.layouts.intern_builtin_adt(adt_name, vec![elem]);
            let raw = match value {
                Some(value) => Some(lowerer.value_to_shared_raw(value, elem, span)?),
                None => None,
            };
            let dst = lowerer.alloc_reg(Type::Int);
            lowerer.emit(Inst::HandleNew {
                dst,
                value: raw,
                kind,
            });
            Ok(lowerer.wrap_handle(id, dst))
        };
        match name {
            "shared" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                Ok(Some(new_handle(self, Some(value), "Shared", 0)?))
            }
            "shared_get" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "Shared", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Shared has no type", span))?;
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleGet {
                    dst: raw,
                    handle: ptr,
                    elem,
                    kind: 0,
                });
                let stored = self.raw_to_value(raw, elem);
                Ok(Some(self.deep_copy_to_heap(stored, 0, args[0].span())?))
            }
            "mutex" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                Ok(Some(new_handle(self, Some(value), "Mutex", 1)?))
            }
            "mutex_get" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "Mutex", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Mutex has no type", span))?;
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleGet {
                    dst: raw,
                    handle: ptr,
                    elem,
                    kind: 1,
                });
                let stored = self.raw_to_value(raw, elem);
                Ok(Some(self.deep_copy_to_heap(stored, 0, args[0].span())?))
            }
            "mutex_set" => {
                arity(2)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "Mutex", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Mutex has no type", span))?;
                let old = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleReadRaw {
                    dst: old,
                    handle: ptr,
                });
                let new_value = self.lower_expr(&args[1])?;
                let raw = self.value_to_shared_raw(new_value, elem, args[1].span())?;
                self.emit(Inst::HandleSet {
                    handle: ptr,
                    value: raw,
                    elem,
                    kind: 1,
                });
                self.deep_free(Value::scalar(elem.ty(), old), 0, true)?;
                Ok(Some(Value::unit()))
            }
            "mutex_update" => {
                arity(2)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "Mutex", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Mutex has no type", span))?;
                self.emit(Inst::HandleLock { handle: ptr });
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleReadRaw {
                    dst: raw,
                    handle: ptr,
                });
                let old_raw = raw;
                let stored = self.raw_to_value(old_raw, elem);
                let current = self.deep_copy_to_heap(stored, 0, span)?;
                let updated = self.lower_lambda_apply(&args[1], &[current], span)?;
                if updated.ty != elem.ty() {
                    return Err(LowerError::new(
                        format!(
                            "mutex_update expects {}, got {}",
                            elem.ty().name(),
                            updated.ty.name()
                        ),
                        args[1].span(),
                    ));
                }
                let new_raw = self.value_to_shared_raw(updated, elem, args[1].span())?;
                self.emit(Inst::HandleWriteRaw {
                    handle: ptr,
                    value: new_raw,
                });
                self.emit(Inst::HandleUnlock { handle: ptr });
                self.deep_free(Value::scalar(elem.ty(), old_raw), 0, true)?;
                Ok(Some(Value::unit()))
            }
            "rwlock" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                Ok(Some(new_handle(self, Some(value), "RwLock", 2)?))
            }
            "rw_read" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "RwLock", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("RwLock has no type", span))?;
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleGet {
                    dst: raw,
                    handle: ptr,
                    elem,
                    kind: 2,
                });
                let stored = self.raw_to_value(raw, elem);
                Ok(Some(self.deep_copy_to_heap(stored, 0, args[0].span())?))
            }
            "rw_write" => {
                arity(2)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "RwLock", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("RwLock has no type", span))?;
                let old = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleReadRaw {
                    dst: old,
                    handle: ptr,
                });
                let new_value = self.lower_expr(&args[1])?;
                let raw = self.value_to_shared_raw(new_value, elem, args[1].span())?;
                self.emit(Inst::HandleSet {
                    handle: ptr,
                    value: raw,
                    elem,
                    kind: 2,
                });
                self.deep_free(Value::scalar(elem.ty(), old), 0, true)?;
                Ok(Some(Value::unit()))
            }
            "send" => {
                arity(2)?;
                let value = self.lower_expr(&args[0])?;
                if let (Type::Int, Some(reg)) = (value.ty, value.reg) {
                    if let Some(pending) = self.pending_chans.get(&reg).copied() {
                        let message = self.lower_expr(&args[1])?;
                        let elem = match pending {
                            Some(elem) => elem,
                            None => {
                                let elem =
                                    elem_type_from(message.ty, args[1].span(), self.layouts)?;
                                self.pending_chans.insert(reg, Some(elem));
                                elem
                            }
                        };
                        let raw = self.value_to_shared_raw(message, elem, args[1].span())?;
                        self.emit(Inst::ChanSend {
                            chan: reg,
                            value: raw,
                            elem,
                        });
                        return Ok(Some(Value::unit()));
                    }
                }
                let (id, ptr) = self.handle_parts(value, "Chan", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Chan has no type", span))?;
                let message = self.lower_expr(&args[1])?;
                let raw = self.value_to_shared_raw(message, elem, args[1].span())?;
                self.emit(Inst::ChanSend {
                    chan: ptr,
                    value: raw,
                    elem,
                });
                Ok(Some(Value::unit()))
            }
            "recv" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                if let (Type::Int, Some(reg)) = (value.ty, value.reg) {
                    if let Some(pending) = self.pending_chans.get(&reg).copied() {
                        let Some(elem) = pending else {
                            return Err(LowerError::new(
                                "recv: channel type was not inferred (send or a Chan[T] annotation is required)",
                                span,
                            ));
                        };
                        let raw = self.alloc_reg(Type::Int);
                        self.emit(Inst::ChanRecv {
                            dst: raw,
                            chan: reg,
                            elem,
                        });
                        let copied =
                            self.deep_copy_to_heap(Value::scalar(elem.ty(), raw), 0, span)?;
                        self.deep_free(Value::scalar(elem.ty(), raw), 0, true)?;
                        return Ok(Some(copied));
                    }
                }
                let (id, ptr) = self.handle_parts(value, "Chan", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Chan has no type", span))?;
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::ChanRecv {
                    dst: raw,
                    chan: ptr,
                    elem,
                });
                let copied = self.deep_copy_to_heap(Value::scalar(elem.ty(), raw), 0, span)?;
                self.deep_free(Value::scalar(elem.ty(), raw), 0, true)?;
                Ok(Some(copied))
            }
            "chan" => {
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleNew {
                    dst,
                    value: None,
                    kind: 3,
                });
                self.pending_chans.insert(dst, None);
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            _ => Ok(None),
        }
    }
}

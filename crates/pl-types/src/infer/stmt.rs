//! Statement type inference: let bindings, assignments, control flow and blocks.

use super::*;

impl Checker {
    pub(crate) fn infer_stmt(&mut self, stmt: &Stmt) -> Result<Type, TypeError> {
        match stmt {
            Stmt::Let {
                name, ty, value, ..
            } => {
                let borrow_start = self
                    .borrows
                    .last()
                    .map(|borrows| borrows.len())
                    .unwrap_or(0);
                let saved_direct = self.direct_lambda;
                self.direct_lambda = matches!(value, Expr::Lambda { .. });
                let inferred = self.infer_expr(value);
                self.direct_lambda = saved_direct;
                let inferred = inferred?;
                if contains_ref(&self.resolve(&inferred)) {
                    if let Some(borrows) = self.borrows.last_mut() {
                        for borrow in borrows.iter_mut().skip(borrow_start) {
                            borrow.persistent = true;
                        }
                    }
                }
                let scheme = if let Some(annotation) = ty {
                    let annotated = self.resolve_type_expr(annotation, &HashMap::new())?;
                    self.unify_or(&annotated, &inferred, value.span())?;
                    Scheme::mono(annotated)
                } else {
                    self.generalize(&inferred)
                };
                self.insert_local(name.name.clone(), scheme);

                let token = match value {
                    Expr::Ref { .. } => self.last_borrow_id,
                    Expr::Ident(source) => self
                        .find_owner(&source.name)
                        .and_then(|owner| owner.borrow_token),
                    _ => None,
                };

                let last_use = last_use_stmt_index(&self.current_block_tail, &name.name);
                let release_at = last_use
                    .map(|index| self.current_stmt_index + 1 + index)
                    .unwrap_or(self.current_stmt_index);

                if let Some(token) = token {
                    for scope in self.borrows.iter_mut().rev() {
                        if let Some(borrow) = scope.iter_mut().find(|borrow| borrow.id == token) {
                            borrow.owners += 1;
                            break;
                        }
                    }

                    if let Some(owner) = self.find_owner_mut(&name.name) {
                        owner.borrow_token = Some(token);
                        owner.release_at = Some(release_at);
                    }
                }

                if let Expr::Lambda { body, .. } = value {
                    self.extend_lambda_captures(body, release_at);
                }

                Ok(Type::Unit)
            }
            Stmt::Assign { target, value, .. } => {
                let value_ty = self.infer_expr(value)?;
                match target {
                    Expr::Ident(ident) => {
                        let scheme = self.lookup(&ident.name).ok_or_else(|| {
                            Diagnostic::unknown_name(
                                format!("unknown variable `{}`", ident.name),
                                ident.span,
                            )
                        })?;
                        let target_ty = self.instantiate(&scheme);
                        self.unify_or(&target_ty, &value_ty, target.span())?;

                        let Some(owner) = self.find_owner_mut(&ident.name) else {
                            return Err(Diagnostic::unknown_name(
                                format!("unknown variable `{}`", ident.name),
                                ident.span,
                            ));
                        };
                        if !owner.field_shared.is_empty() || !owner.field_mut.is_empty() {
                            return Err(Diagnostic::linearity(
                                format!(
                                    "cannot assign to `{}`: its fields are borrowed",
                                    ident.name
                                ),
                                ident.span,
                            ));
                        }
                        match owner.state {
                            OwnerState::Moved => {
                                if owner.linear {
                                    Err(Diagnostic::linearity(
                                        "cannot reassign a linear value; consume it first",
                                        ident.span,
                                    ))
                                } else {
                                    owner.state = OwnerState::Available;
                                    Ok(Type::Unit)
                                }
                            }
                            OwnerState::MutBorrowed | OwnerState::Shared(_) => {
                                Err(Diagnostic::linearity(
                                    format!("cannot assign to `{}`: it is borrowed", ident.name),
                                    ident.span,
                                ))
                            }
                            OwnerState::Available => {
                                if owner.linear {
                                    Err(Diagnostic::linearity(
                                        "cannot reassign a linear value; consume it first",
                                        ident.span,
                                    ))
                                } else {
                                    Ok(Type::Unit)
                                }
                            }
                        }
                    }
                    Expr::Unary {
                        op: UnOp::Deref,
                        expr,
                        span,
                    } => {
                        let target_ty = self.infer_place_type(target)?;
                        let reference = self.infer_expr(expr)?;
                        match self.resolve(&reference) {
                            Type::Ref { mutable: true, .. } => {}
                            Type::Ref { mutable: false, .. } => {
                                return Err(Diagnostic::linearity(
                                    "cannot write through `&T`; `&mut T` is required",
                                    *span,
                                ));
                            }
                            other => {
                                return Err(Diagnostic::linearity(
                                    format!("cannot dereference {other}"),
                                    *span,
                                ));
                            }
                        }
                        self.unify_or(&target_ty, &value_ty, *span)?;
                        Ok(Type::Unit)
                    }
                    other => Err(Diagnostic::declaration(
                        "assignment is only supported for variables",
                        other.span(),
                    )),
                }
            }
            Stmt::Expr(expr) => self.infer_expr(expr),
            Stmt::Return { value, span } => {
                if let Some(Expr::Lambda { body, .. }) = value {
                    if self.lambda_captures_ref(body) {
                        return Err(Diagnostic::linearity(
                            "cannot return a closure that captures a reference (M3g)",
                            *span,
                        ));
                    }
                }
                let value_ty = match value {
                    Some(expr) => self.infer_expr(expr)?,
                    None => Type::Unit,
                };
                let ret =
                    self.current_return.last().cloned().ok_or_else(|| {
                        Diagnostic::declaration("`return` outside a function", *span)
                    })?;
                if contains_ref(&value_ty) {
                    let Some(expr) = value else {
                        return Err(Diagnostic::linearity(
                            "reference return without an expression",
                            *span,
                        ));
                    };
                    self.ensure_ref_return(expr, *span)?;
                }
                self.unify_or(&value_ty, &ret, *span)?;
                self.ensure_no_live_linear(*span)?;
                Ok(Type::Never)
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => Ok(Type::Never),
            Stmt::While { cond, body, span } => {
                let cond_ty = self.infer_expr(cond)?;
                self.unify_or(&cond_ty, &Type::Bool, cond.span())?;

                let before = self.snapshot_owners();
                let body_result = self.infer_block(body);
                let after = self.snapshot_owners();
                // `while true { ...; break }` runs at most once,
                // so the state after the body can be used as the exit state.
                let single_pass = matches!(cond, Expr::Bool { value: true, .. })
                    && block_exits_after_single_pass(body);
                let merged = if single_pass {
                    after
                } else {
                    self.merge_owner_snapshots(&before, &before, &after, *span)?
                };
                self.restore_owners(merged);
                body_result?;
                Ok(Type::Unit)
            }
            Stmt::For {
                name,
                iterable,
                body,
                span,
            } => {
                let iter_ty = self.infer_expr(iterable)?;
                let resolved = self.resolve(&iter_ty);
                let element = match resolved {
                    Type::List(inner) => *inner,
                    Type::Str => Type::Char,
                    Type::Bytes => Type::Int(IntWidth::I64),
                    Type::Var(_) => {
                        let inner = self.fresh();
                        self.unify_or(
                            &iter_ty,
                            &Type::List(Box::new(inner.clone())),
                            iterable.span(),
                        )?;
                        inner
                    }
                    other => {
                        return Err(Diagnostic::type_mismatch(
                            format!("`for` cannot iterate over {other}"),
                            *span,
                        ));
                    }
                };

                let before = self.snapshot_owners();
                self.push_scope();
                self.insert_local(name.name.clone(), Scheme::mono(element));
                let body_result = self.infer_block(body);
                let exit = self.pop_scope();
                let after = self.snapshot_owners();
                let merged = self.merge_owner_snapshots(&before, &before, &after, *span)?;
                self.restore_owners(merged);
                body_result?;
                exit?;
                Ok(Type::Unit)
            }
        }
    }
}

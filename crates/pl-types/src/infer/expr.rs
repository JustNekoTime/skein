//! Expression type inference: literals, calls, pipelines, records and closures.

use super::*;

impl Checker {
    pub(crate) fn infer_expr(&mut self, expr: &Expr) -> Result<Type, TypeError> {
        match expr {
            Expr::Int { suffix, .. } => Ok(Type::Int(
                (*suffix)
                    .map(IntWidth::from_suffix)
                    .unwrap_or(IntWidth::I64),
            )),
            Expr::Float { .. } => Ok(Type::Float),
            Expr::Bool { .. } => Ok(Type::Bool),
            Expr::Str { value, span } => {
                self.check_interpolation(value, *span)?;
                Ok(Type::Str)
            }
            Expr::Char { .. } => Ok(Type::Char),
            Expr::Bytes { .. } => Ok(Type::Bytes),
            Expr::Unit { .. } => Ok(Type::Unit),
            Expr::Ident(ident) => {
                let is_local = self
                    .locals
                    .iter()
                    .rev()
                    .any(|scope| scope.contains_key(&ident.name));
                if !is_local && !self.variant_visible_from(&ident.name, false) {
                    return Err(Diagnostic::visibility(
                        format!(
                            "variant `{}` is not visible from the current module",
                            ident.name
                        ),
                        ident.span,
                    ));
                }
                if !is_local {
                    if let Some(visibility) = self.function_modules.get(&ident.name) {
                        if !self.function_visible_from(visibility) {
                            let from = if self.current_module.is_empty() {
                                "the top level".to_string()
                            } else {
                                format!("module `{}`", self.current_module.join("::"))
                            };
                            return Err(Diagnostic::visibility(
                                format!(
                                    "function `{}` is not visible from {from}; add `use {}`",
                                    ident.name, visibility.qualified
                                ),
                                ident.span,
                            ));
                        }
                    }
                }
                if self.borrow_only {
                    self.check_owner_borrow(&ident.name, ident.span)?;
                } else {
                    self.use_owner(&ident.name, ident.span)?;
                }
                let scheme = self.lookup(&ident.name).ok_or_else(|| {
                    let mut message = format!("unknown name `{}`", ident.name);
                    if let Some(suggestion) = self.suggest_name(&ident.name) {
                        message.push_str(&format!("; did you mean `{suggestion}`?"));
                    }
                    Diagnostic::unknown_name(message, ident.span)
                })?;
                Ok(self.instantiate(&scheme))
            }
            Expr::Path { segments, span } => {
                let full = segments
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect::<Vec<_>>()
                    .join("::");
                let last_name = segments
                    .last()
                    .map(|segment| segment.name.as_str())
                    .unwrap_or("");
                if !self.variant_visible_from(last_name, segments.len() > 1) {
                    return Err(Diagnostic::visibility(
                        format!("variant `{last_name}` is not visible from the current module"),
                        *span,
                    ));
                }
                if let Some(visibility) = self.qualified_functions.get(&full) {
                    if !visibility.is_pub
                        && visibility.module != self.current_module
                        && !self.current_module.starts_with(&visibility.module)
                    {
                        return Err(Diagnostic::visibility(
                            format!("function `{full}` is not public"),
                            *span,
                        ));
                    }
                }
                if let Some(scheme) = self.lookup(&full) {
                    return Ok(self.instantiate(&scheme));
                }
                let last = segments.last().unwrap();
                let scheme = self.lookup(&last.name).ok_or_else(|| {
                    let mut message = format!("unknown path `{full}`");
                    let suggestion = self
                        .suggest_name(&full)
                        .or_else(|| self.suggest_name(&last.name));
                    if let Some(suggestion) = suggestion {
                        message.push_str(&format!("; did you mean `{suggestion}`?"));
                    }
                    Diagnostic::unknown_name(message, *span)
                })?;
                Ok(self.instantiate(&scheme))
            }
            Expr::List { items, .. } => {
                let element = self.fresh();
                for item in items {
                    let ty = self.infer_expr(item)?;
                    self.unify_or(&element, &ty, item.span())?;
                }
                Ok(Type::List(Box::new(self.resolve(&element))))
            }
            Expr::Tuple { items, .. } => {
                let mut types = Vec::new();
                for item in items {
                    types.push(self.infer_expr(item)?);
                }
                Ok(Type::Tuple(types))
            }
            Expr::Record { fields, .. } => {
                let mut types = Vec::new();
                for (name, value) in fields {
                    types.push((name.name.clone(), self.infer_expr(value)?));
                }
                Ok(Type::Record {
                    fields: types,
                    tail: None,
                })
            }
            Expr::Unary { op, expr, span } => {
                let ty = self.infer_expr(expr)?;
                self.infer_unary(*op, ty, *span)
            }
            Expr::Binary { op, lhs, rhs, span } => {
                let comparison = matches!(
                    op,
                    BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge
                );
                let (left, right) = if comparison {
                    (
                        self.infer_expr_borrowed(lhs)?,
                        self.infer_expr_borrowed(rhs)?,
                    )
                } else {
                    (self.infer_expr(lhs)?, self.infer_expr(rhs)?)
                };
                self.infer_binary(*op, left, right, *span)
            }
            Expr::Pipeline { stages, span } => self.infer_pipeline(stages, *span),
            Expr::Call { callee, args, span } => {
                let callee_ty = self.infer_expr(callee)?;
                let borrowing = matches!(
                    callee.as_ref(),
                    Expr::Ident(ident) if matches!(
                        ident.name.as_str(),
                        "len" | "clone" | "str" | "println" | "print" | "type_of" | "assert_eq"
                    )
                ) || matches!(
                    callee.as_ref(),
                    Expr::Path { segments, .. } if segments.last().is_some_and(|segment| matches!(
                        segment.name.as_str(),
                        "len" | "clone" | "str" | "println" | "print" | "type_of" | "assert_eq"
                    ))
                );
                let mut arg_types = Vec::new();
                for arg in args {
                    arg_types.push(if borrowing {
                        self.infer_expr_borrowed(arg)?
                    } else {
                        self.infer_expr(arg)?
                    });
                }
                self.apply_function(callee_ty, arg_types, *span)
            }
            Expr::Field { base, field, span } => {
                self.check_path_read(expr, *span)?;
                let base_ty = self.infer_place_type(base)?;
                self.field_type(&base_ty, field, *span)
            }
            Expr::Index { base, index, span } => {
                self.check_path_read(expr, *span)?;
                let base_ty = self.infer_place_type(base)?;
                self.index_type(&base_ty, index, *span)
            }
            Expr::Lambda { params, body, .. } => {
                let direct = std::mem::replace(&mut self.direct_lambda, false);
                self.push_scope();
                let mut param_types = Vec::new();
                for param in params {
                    let ty = self.fresh();
                    self.insert_local(param.name.clone(), Scheme::mono(ty.clone()));
                    param_types.push(ty);
                }
                let body_ty = self.infer_expr(body);
                let exit = self.pop_scope();
                self.direct_lambda = direct;
                if !direct {
                    self.extend_lambda_captures(body, usize::MAX);
                }
                let body_ty = body_ty?;
                exit?;
                Ok(Type::Function(param_types, Box::new(body_ty)))
            }
            Expr::Ref {
                mutable,
                expr,
                span,
            } => self.infer_ref(*mutable, expr, *span),
            Expr::Question { expr, span } => {
                let inner = self.infer_expr(expr)?;
                self.infer_question(inner, *span)
            }
            Expr::If {
                cond,
                then_block,
                else_branch,
                span,
            } => {
                let cond_ty = self.infer_expr(cond)?;
                self.unify_or(&cond_ty, &Type::Bool, cond.span())?;

                let before = self.snapshot_owners();
                let then_ty = self.infer_block(then_block)?;
                let after_then = self.snapshot_owners();

                self.restore_owners(before.clone());
                let else_ty = match else_branch {
                    Some(branch) => self.infer_expr(branch)?,
                    None => Type::Unit,
                };
                let after_else = self.snapshot_owners();

                let merged =
                    self.merge_owner_snapshots(&before, &after_then, &after_else, *span)?;
                self.restore_owners(merged);

                self.unify_or(&then_ty, &else_ty, *span)?;
                let then_resolved = self.resolve(&then_ty);
                if then_resolved == Type::Never {
                    Ok(self.resolve(&else_ty))
                } else {
                    Ok(then_resolved)
                }
            }
            Expr::Match {
                scrutinee,
                arms,
                span,
            } => {
                let subject_ty = self.infer_expr(scrutinee)?;
                if arms.is_empty() {
                    return Err(Diagnostic::declaration("`match` with no arms", *span));
                }

                let before = self.snapshot_owners();
                let mut merged = before.clone();

                let mut result_ty = None;
                for arm in arms {
                    self.restore_owners(before.clone());
                    self.push_scope();
                    let pattern_result = self.infer_pattern(&arm.pattern, &subject_ty);
                    if let Err(error) = pattern_result {
                        let _ = self.pop_scope();
                        return Err(error);
                    }

                    let body_result = (|| {
                        if let Some(guard) = &arm.guard {
                            let guard_ty = self.infer_expr(guard)?;
                            self.unify_or(&guard_ty, &Type::Bool, guard.span())?;
                        }
                        self.infer_expr(&arm.body)
                    })();
                    let exit = self.pop_scope();
                    let after_arm = self.snapshot_owners();

                    let body_ty = body_result?;
                    exit?;
                    merged = self.merge_owner_snapshots(&before, &merged, &after_arm, *span)?;
                    let resolved = self.resolve(&body_ty);
                    if resolved == Type::Never {
                        continue;
                    }
                    match &result_ty {
                        Some(existing) => {
                            self.unify_or(existing, &body_ty, arm.body.span())?;
                        }
                        None => result_ty = Some(body_ty),
                    }
                }

                self.restore_owners(merged);
                self.check_match_exhaustive(&subject_ty, arms, *span)?;
                Ok(result_ty.unwrap_or(Type::Never))
            }
            Expr::Block(block) => self.infer_block(block),
            Expr::SectionLeft { op, lhs, span } => {
                let left = self.infer_expr(lhs)?;
                let right = self.fresh();
                let result = self.infer_binary(*op, left, right.clone(), *span)?;
                Ok(Type::Function(vec![right], Box::new(result)))
            }
            Expr::SectionRight { op, rhs, span } => {
                let right = self.infer_expr(rhs)?;
                let left = self.fresh();
                let result = self.infer_binary(*op, left.clone(), right, *span)?;
                Ok(Type::Function(vec![left], Box::new(result)))
            }
            Expr::Quote { name, span } => {
                let scheme = self.lookup(&name.name).ok_or_else(|| {
                    let mut message = format!("unknown word `{}`", name.name);
                    if let Some(suggestion) = self.suggest_name(&name.name) {
                        message.push_str(&format!("; did you mean `{suggestion}`?"));
                    }
                    Diagnostic::unknown_name(message, *span)
                })?;
                Ok(self.instantiate(&scheme))
            }
            Expr::Solve { goal, span } => self.infer_solve(goal, *span),
            Expr::Spawn { block, span } => {
                for scope in &self.owners {
                    for (name, owner) in scope {
                        let used = block
                            .stmts
                            .iter()
                            .any(|stmt| count_uses_stmt(stmt, name, false).0 > 0);
                        if used && !self.type_supports_trait(&owner.ty, "Send") {
                            return Err(Diagnostic::trait_bound(
                                format!(
                                    "spawn: captured value `{name}` of type {} is not Send",
                                    owner.ty
                                ),
                                *span,
                            ));
                        }
                    }
                }
                let ty = self.infer_block(block)?;
                if !self.type_supports_trait(&ty, "Send") {
                    return Err(Diagnostic::trait_bound(
                        format!("spawn: result of type {ty} is not Send"),
                        *span,
                    ));
                }
                Ok(Type::Adt("Task".into(), vec![ty]))
            }
            Expr::Await { expr, span } => {
                let ty = self.infer_expr(expr)?;
                match self.resolve(&ty) {
                    Type::Adt(name, args) if name == "Task" && args.len() == 1 => {
                        Ok(args[0].clone())
                    }
                    other => Err(Diagnostic::type_mismatch(
                        format!("await expects Task[T], got {other}"),
                        *span,
                    )),
                }
            }
        }
    }
}

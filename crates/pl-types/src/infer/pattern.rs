//! Pattern type inference: bindings, tuples, ADTs, records and range patterns.

use super::*;

impl Checker {
    pub(crate) fn infer_pattern(
        &mut self,
        pattern: &Pattern,
        expected: &Type,
    ) -> Result<(), TypeError> {
        match pattern {
            Pattern::Wildcard { .. } => Ok(()),
            Pattern::Ident(ident) => {
                if !self.variant_visible_from(&ident.name, false) {
                    return Err(Diagnostic::visibility(
                        format!(
                            "variant `{}` is not visible from the current module",
                            ident.name
                        ),
                        ident.span,
                    ));
                }
                let uppercase = ident
                    .name
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_uppercase());
                if uppercase {
                    if let Some(scheme) = self.lookup(&ident.name) {
                        let ty = self.instantiate(&scheme);
                        let resolved = self.resolve(&ty);
                        if let Type::Function(_, _) = resolved {
                            return Err(Diagnostic::arity(
                                format!("constructor `{}` requires arguments", ident.name),
                                ident.span,
                            ));
                        }
                        return self.unify_or(expected, &ty, ident.span);
                    }
                }
                self.insert_local(ident.name.clone(), Scheme::mono(expected.clone()));
                Ok(())
            }
            Pattern::Literal { value, span } => {
                let ty = self.literal_type(value, *span)?;
                self.unify_or(expected, &ty, *span)
            }
            Pattern::List { items, rest, span } => {
                let element = self.fresh();
                self.unify_or(expected, &Type::List(Box::new(element.clone())), *span)?;
                for item in items {
                    self.infer_pattern(item, &element)?;
                }
                if let Some(rest) = rest {
                    match rest.as_ref() {
                        Pattern::Wildcard { .. } => {}
                        Pattern::Ident(ident) => {
                            self.insert_local(
                                ident.name.clone(),
                                Scheme::mono(Type::List(Box::new(element))),
                            );
                        }
                        other => {
                            self.infer_pattern(other, &Type::List(Box::new(element)))?;
                        }
                    }
                }
                Ok(())
            }
            Pattern::Tuple { items, span } => {
                let resolved = self.resolve(expected);
                let types = match resolved {
                    Type::Tuple(types) => types,
                    Type::Var(_) => {
                        let types = (0..items.len()).map(|_| self.fresh()).collect::<Vec<_>>();
                        self.unify_or(expected, &Type::Tuple(types.clone()), *span)?;
                        types
                    }
                    other => {
                        return Err(Diagnostic::pattern(
                            format!("tuple pattern does not match {other}"),
                            *span,
                        ));
                    }
                };
                if types.len() != items.len() {
                    return Err(Diagnostic::pattern("tuple length mismatch", *span));
                }
                for (pattern, ty) in items.iter().zip(types.iter()) {
                    self.infer_pattern(pattern, ty)?;
                }
                Ok(())
            }
            Pattern::Record { fields, span } => {
                let mut resolved = self.resolve(expected);
                while let Type::Linear { inner, .. } = resolved {
                    resolved = self.resolve(&inner);
                }
                let field_types = match resolved {
                    Type::Record { fields, .. } => fields,
                    Type::Var(_) => {
                        let mut types = Vec::new();
                        for (name, _) in fields {
                            types.push((name.name.clone(), self.fresh()));
                        }
                        self.unify_or(
                            expected,
                            &Type::Record {
                                fields: types.clone(),
                                tail: None,
                            },
                            *span,
                        )?;
                        types
                    }
                    other => {
                        return Err(Diagnostic::pattern(
                            format!("record pattern does not match {other}"),
                            *span,
                        ));
                    }
                };

                for (name, pattern) in fields {
                    let Some((_, ty)) = field_types.iter().find(|(field, _)| field == &name.name)
                    else {
                        return Err(Diagnostic::unknown_name(
                            format!("record has no field `{}`", name.name),
                            *span,
                        ));
                    };
                    match pattern {
                        Some(pattern) => self.infer_pattern(pattern, ty)?,
                        None => self.insert_local(name.name.clone(), Scheme::mono(ty.clone())),
                    }
                }
                Ok(())
            }
            Pattern::Constructor { path, args, span } => {
                let name = path.last().map(|p| p.name.clone()).unwrap_or_default();
                let scheme = self.lookup(&name).ok_or_else(|| {
                    Diagnostic::unknown_name(format!("unknown constructor `{name}`"), *span)
                })?;
                let constructor_ty = self.instantiate(&scheme);
                let resolved = self.resolve(&constructor_ty);

                if args.is_empty() {
                    return self.unify_or(expected, &constructor_ty, *span);
                }

                let Type::Function(fields, result) = resolved else {
                    return Err(Diagnostic::arity(
                        format!("constructor `{name}` takes no arguments"),
                        *span,
                    ));
                };
                if fields.len() != args.len() {
                    return Err(Diagnostic::arity(
                        format!("constructor `{name}` expects {} arguments", fields.len()),
                        *span,
                    ));
                }
                self.unify_or(expected, &result, *span)?;
                for (pattern, ty) in args.iter().zip(fields.iter()) {
                    self.infer_pattern(pattern, ty)?;
                }
                Ok(())
            }
            Pattern::Or { left, right, span } => {
                let before_names: HashSet<String> = self
                    .locals
                    .last()
                    .map(|scope| scope.keys().cloned().collect())
                    .unwrap_or_default();
                let locals_before = self.locals.last().cloned();
                let owners_before = self.owners.last().cloned();
                let borrows_before = self.borrows.last().cloned();

                self.infer_pattern(left, expected)?;
                let left_names: HashSet<String> = self
                    .locals
                    .last()
                    .map(|scope| scope.keys().cloned().collect())
                    .unwrap_or_default();
                let left_bindings: HashSet<String> =
                    left_names.difference(&before_names).cloned().collect();

                if let (Some(scope), Some(before)) = (self.locals.last_mut(), locals_before) {
                    *scope = before;
                }
                if let (Some(scope), Some(before)) = (self.owners.last_mut(), owners_before) {
                    *scope = before;
                }
                if let (Some(scope), Some(before)) = (self.borrows.last_mut(), borrows_before) {
                    *scope = before;
                }

                self.infer_pattern(right, expected)?;
                let right_names: HashSet<String> = self
                    .locals
                    .last()
                    .map(|scope| scope.keys().cloned().collect())
                    .unwrap_or_default();
                let right_bindings: HashSet<String> =
                    right_names.difference(&before_names).cloned().collect();

                if left_bindings != right_bindings {
                    return Err(Diagnostic::pattern(
                        "or-pattern branches must bind the same names",
                        *span,
                    ));
                }
                Ok(())
            }
        }
    }
}

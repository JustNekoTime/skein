//! Type checking of logic clauses: goals, terms and arithmetic guards.
//!
//! These are still methods on `Checker`; they live apart from `lib.rs`
//! because Datalog-style clauses (`rel` declarations, facts and queries)
//! type-check through their own small layer of term and variable inference.

use super::*;

impl Checker {
    pub(crate) fn check_logic_goal(
        &mut self,
        goal: &LogicGoal,
        vars: &mut HashMap<String, Type>,
        mut query_fields: Option<&mut Vec<String>>,
    ) -> Result<(), TypeError> {
        match goal {
            LogicGoal::True { .. } | LogicGoal::Cut { .. } => Ok(()),
            LogicGoal::Atom { name, args, span } => {
                let Some(relation) = self.relations.get(name).cloned() else {
                    return Err(Diagnostic::unknown_name(
                        format!("unknown relation `{name}`"),
                        *span,
                    ));
                };
                if relation.params.len() != args.len() {
                    return Err(Diagnostic::arity(
                        format!(
                            "relation `{name}` expects {} arguments, got {}",
                            relation.params.len(),
                            args.len()
                        ),
                        *span,
                    ));
                }
                let mut query = query_fields;
                for (term, expected) in args.iter().zip(relation.params.iter()) {
                    let actual = self.logic_term_type(term, vars)?;
                    self.unify_or(&actual, expected, term.span())?;
                    if let Some(fields) = query.as_deref_mut() {
                        if let LogicTerm::Var {
                            name, query: true, ..
                        } = term
                        {
                            if !fields.contains(name) {
                                fields.push(name.clone());
                            }
                        }
                    }
                }
                Ok(())
            }
            LogicGoal::And { goals, .. } => {
                for goal in goals {
                    self.check_logic_goal(goal, vars, query_fields.as_deref_mut())?;
                }
                Ok(())
            }
            LogicGoal::Or { goals, span } => {
                let base = vars.clone();
                let mut merged: Option<HashMap<String, Type>> = None;
                let mut merged_fields: Option<Vec<String>> = None;
                for branch in goals {
                    let mut branch_vars = base.clone();
                    let mut branch_fields = Vec::new();
                    self.check_logic_goal(branch, &mut branch_vars, Some(&mut branch_fields))?;
                    match &merged {
                        None => {
                            merged = Some(branch_vars);
                            merged_fields = Some(branch_fields);
                        }
                        Some(existing) => {
                            for (name, ty) in &branch_vars {
                                if let Some(other) = existing.get(name) {
                                    self.unify_or(ty, other, *span)?;
                                }
                            }
                            if let Some(existing_fields) = &merged_fields {
                                let mut sorted = existing_fields.clone();
                                sorted.sort();
                                let mut branch_sorted = branch_fields.clone();
                                branch_sorted.sort();
                                if sorted != branch_sorted {
                                    return Err(Diagnostic::logic_clause(
                                        "or branches bind different ?variables",
                                        *span,
                                    ));
                                }
                            }
                        }
                    }
                }
                if let Some(merged) = merged {
                    for (name, ty) in merged {
                        vars.insert(name, self.resolve(&ty));
                    }
                }
                if let (Some(fields), Some(out)) = (merged_fields, query_fields) {
                    for field in fields {
                        if !out.contains(&field) {
                            out.push(field);
                        }
                    }
                }
                Ok(())
            }
            LogicGoal::Not { goal, span } => {
                let mut inner_vars = vars.clone();
                self.check_logic_goal(goal, &mut inner_vars, None)?;
                for name in logic_goal_vars(goal) {
                    if !vars.contains_key(&name) {
                        return Err(Diagnostic::logic_clause(
                            format!("`not`: variable `{name}` must be bound before not"),
                            *span,
                        ));
                    }
                }
                Ok(())
            }
            LogicGoal::Is { target, expr, span } => {
                let ty = self.logic_arith_type(expr, vars, *span)?;
                let LogicTerm::Var { name, .. } = target else {
                    return Err(Diagnostic::logic_clause(
                        "`is` expects a variable on the left",
                        *span,
                    ));
                };
                let existing = vars.get(name).cloned();
                if let Some(existing) = existing {
                    self.unify_or(&existing, &ty, *span)?;
                } else {
                    vars.insert(name.clone(), ty);
                }
                Ok(())
            }
        }
    }

    pub(crate) fn logic_term_type(
        &mut self,
        term: &LogicTerm,
        vars: &mut HashMap<String, Type>,
    ) -> Result<Type, TypeError> {
        match term {
            LogicTerm::Var { name, span, .. } => {
                if let Some(ty) = vars.get(name) {
                    Ok(ty.clone())
                } else {
                    let ty = self.fresh();
                    vars.insert(name.clone(), ty.clone());
                    let _ = span;
                    Ok(ty)
                }
            }
            LogicTerm::Atom { .. } | LogicTerm::Str { .. } => Ok(Type::Str),
            LogicTerm::Int { .. } => Ok(Type::Int(IntWidth::I64)),
            LogicTerm::Float { .. } => Ok(Type::Float),
            LogicTerm::Bool { .. } => Ok(Type::Bool),
            LogicTerm::Unit { .. } => Ok(Type::Unit),
            LogicTerm::List { items, span } => {
                let element = self.fresh();
                for item in items {
                    let ty = self.logic_term_type(item, vars)?;
                    self.unify_or(&element, &ty, *span)?;
                }
                Ok(Type::List(Box::new(self.resolve(&element))))
            }
            LogicTerm::Record { fields, span: _ } => {
                let mut resolved = Vec::new();
                for (name, value) in fields {
                    resolved.push((name.name.clone(), self.logic_term_type(value, vars)?));
                }
                Ok(Type::Record {
                    fields: resolved,
                    tail: None,
                })
            }
        }
    }

    fn logic_arith_type(
        &mut self,
        expr: &Expr,
        vars: &HashMap<String, Type>,
        span: Span,
    ) -> Result<Type, TypeError> {
        match expr {
            Expr::Int { .. } => Ok(Type::Int(IntWidth::I64)),
            Expr::Float { .. } => Ok(Type::Float),
            Expr::Ident(ident) => vars.get(&ident.name).cloned().ok_or_else(|| {
                Diagnostic::logic_clause(
                    format!("`is`: variable `{}` must be bound", ident.name),
                    span,
                )
            }),
            Expr::Unary {
                op: UnOp::Neg,
                expr,
                ..
            } => {
                let ty = self.logic_arith_type(expr, vars, span)?;
                self.unify_or(&ty, &Type::Int(IntWidth::I64), span)?;
                Ok(ty)
            }
            Expr::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod,
                lhs,
                rhs,
                ..
            } => {
                let left = self.logic_arith_type(lhs, vars, span)?;
                let right = self.logic_arith_type(rhs, vars, span)?;
                if matches!(self.resolve(&left), Type::Float)
                    || matches!(self.resolve(&right), Type::Float)
                {
                    Ok(Type::Float)
                } else {
                    self.unify_or(&left, &Type::Int(IntWidth::I64), span)?;
                    self.unify_or(&right, &Type::Int(IntWidth::I64), span)?;
                    Ok(Type::Int(IntWidth::I64))
                }
            }
            other => Err(Diagnostic::logic_clause(
                format!("`is`: unsupported expression {}", other.span().start),
                span,
            )),
        }
    }
}

fn logic_goal_vars(goal: &LogicGoal) -> Vec<String> {
    fn term_vars(term: &LogicTerm, out: &mut Vec<String>) {
        match term {
            LogicTerm::Var { name, .. } => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
            LogicTerm::List { items, .. } => {
                for item in items {
                    term_vars(item, out);
                }
            }
            LogicTerm::Record { fields, .. } => {
                for (_, value) in fields {
                    term_vars(value, out);
                }
            }
            _ => {}
        }
    }
    fn visit(goal: &LogicGoal, out: &mut Vec<String>) {
        match goal {
            LogicGoal::Atom { args, .. } => {
                for arg in args {
                    term_vars(arg, out);
                }
            }
            LogicGoal::And { goals, .. } | LogicGoal::Or { goals, .. } => {
                for goal in goals {
                    visit(goal, out);
                }
            }
            LogicGoal::Not { goal, .. } => visit(goal, out),
            LogicGoal::Is { target, expr, .. } => {
                term_vars(target, out);
                if let Expr::Ident(ident) = expr.as_ref() {
                    if !out.contains(&ident.name) {
                        out.push(ident.name.clone());
                    }
                }
            }
            LogicGoal::Cut { .. } | LogicGoal::True { .. } => {}
        }
    }
    let mut out = Vec::new();
    visit(goal, &mut out);
    out
}

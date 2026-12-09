//! `impl` collection: recording trait and relation implementations of types.

use super::*;

impl Checker {
    pub(crate) fn collect_impls(&mut self, program: &Program) -> Result<(), TypeError> {
        let mut decls = Vec::new();
        collect_impl_decls_with_modules(&program.items, &mut Vec::new(), &mut decls);

        for (decl, module) in decls {
            self.current_module = module;
            let trait_name = decl.trait_name.name.clone();
            if !self.trait_visible_from(&trait_name) {
                return Err(Diagnostic::visibility(
                    format!("trait `{trait_name}` is not visible from the current module"),
                    decl.trait_name.span,
                ));
            }
            let Some(trait_def) = self.traits.get(&trait_name).cloned() else {
                return Err(Diagnostic::unknown_name(
                    format!("unknown trait `{trait_name}`"),
                    decl.trait_name.span,
                ));
            };
            if decl.trait_args.len() != 1 {
                return Err(Diagnostic::arity(
                    "in v1, an impl must specify exactly one type argument",
                    decl.span,
                ));
            }

            let mut type_vars = Vec::new();
            let mut type_map = HashMap::new();
            let mut bounds = Vec::new();
            for (index, param) in decl.type_params.iter().enumerate() {
                let var = self.fresh_var();
                type_vars.push(var);
                type_map.insert(param.name.name.clone(), var);
                self.var_names.insert(var, param.name.name.clone());
                self.rigid.insert(var);
                if !param.bounds.is_empty() {
                    let names: Vec<String> = param
                        .bounds
                        .iter()
                        .map(|bound| bound.name.clone())
                        .collect();
                    self.var_bounds
                        .entry(var)
                        .or_default()
                        .extend(names.iter().cloned());
                    bounds.push((index, names));
                }
            }

            let impl_ty = self.resolve_type_expr(&decl.trait_args[0], &type_map)?;
            if type_vars.is_empty() {
                if !is_concrete_impl_type(&impl_ty) {
                    return Err(Diagnostic::declaration(
                        "impl currently supports only concrete primitive/ADT types \
                         or generic parameters via `impl[T]`",
                        decl.trait_args[0].span(),
                    ));
                }
            } else {
                let mut used = HashSet::new();
                impl_ty.free_vars(&mut used);
                if !type_vars.iter().any(|var| used.contains(var)) {
                    return Err(Diagnostic::declaration(
                        "generic impl does not use its type parameters",
                        decl.span,
                    ));
                }
            }
            if self
                .impls
                .iter()
                .any(|existing| existing.trait_name == trait_name && existing.ty == impl_ty)
            {
                return Err(Diagnostic::duplicate(
                    "duplicate impl for this type",
                    decl.span,
                ));
            }

            let subst: HashMap<TypeVar, Type> = [(trait_def.param_var, impl_ty.clone())]
                .into_iter()
                .collect();
            let mut method_names = HashSet::new();

            for trait_method in &trait_def.methods {
                let Some(function) = decl
                    .methods
                    .iter()
                    .find(|function| function.name.name == trait_method.name)
                else {
                    if trait_method.has_default {
                        continue;
                    }
                    return Err(Diagnostic::declaration(
                        format!("impl is missing method `{}`", trait_method.name),
                        decl.span,
                    ));
                };
                if !function.type_params.is_empty() {
                    return Err(Diagnostic::declaration(
                        "generic methods in impls are not supported yet",
                        function.span,
                    ));
                }
                if function.is_async {
                    return Err(Diagnostic::declaration(
                        "async methods in impls are not supported yet",
                        function.span,
                    ));
                }
                method_names.insert(function.name.name.clone());

                let expected_params: Vec<Type> = trait_method
                    .params
                    .iter()
                    .map(|ty| subst_type(ty, &subst))
                    .collect();
                let expected_ret = subst_type(&trait_method.ret, &subst);

                if function.params.len() != expected_params.len() {
                    return Err(Diagnostic::arity(
                        format!(
                            "method `{}` expects {} parameters",
                            trait_method.name,
                            expected_params.len()
                        ),
                        function.span,
                    ));
                }

                let mut actual_params = Vec::new();
                for param in &function.params {
                    actual_params.push(self.resolve_type_expr(&param.ty, &type_map)?);
                }
                for (actual, expected) in actual_params.iter().zip(expected_params.iter()) {
                    self.unify_or(actual, expected, function.span)?;
                }
                let actual_ret = match &function.ret {
                    Some(ty) => self.resolve_type_expr(ty, &type_map)?,
                    None => self.fresh(),
                };
                self.unify_or(&actual_ret, &expected_ret, function.span)?;

                let ref_params: Vec<RefParam> = function
                    .params
                    .iter()
                    .zip(actual_params.iter())
                    .filter_map(|(param, ty)| {
                        if let Type::Ref { lifetime, .. } = self.resolve(ty) {
                            Some(RefParam {
                                name: param.name.name.clone(),
                                lifetime,
                            })
                        } else {
                            None
                        }
                    })
                    .collect();

                self.push_scope();
                for (param, ty) in function.params.iter().zip(actual_params.iter()) {
                    self.insert_local(param.name.name.clone(), Scheme::mono(ty.clone()));
                }
                self.current_return.push(actual_ret.clone());
                self.current_ref_params.push(ref_params);
                let body_ty = self.infer_block(&function.body);
                let result = match body_ty {
                    Ok(ty) => self.unify_or(&ty, &actual_ret, function.body.span),
                    Err(error) => Err(error),
                };
                if contains_ref(&self.resolve(&actual_ret)) {
                    if let Err(error) = self.check_ref_return_block(&function.body) {
                        self.current_ref_params.pop();
                        self.current_return.pop();
                        let _ = self.pop_scope();
                        return Err(error);
                    }
                }
                self.current_ref_params.pop();
                self.current_return.pop();
                let exit = self.pop_scope();
                result?;
                exit?;
            }

            for function in &decl.methods {
                if !method_names.contains(&function.name.name) {
                    return Err(Diagnostic::declaration(
                        format!(
                            "method `{}` is not declared in trait `{trait_name}`",
                            function.name.name
                        ),
                        function.name.span,
                    ));
                }
            }

            self.impls.push(ImplDef {
                trait_name,
                ty: impl_ty,
                type_vars,
                bounds,
            });
        }

        Ok(())
    }
}

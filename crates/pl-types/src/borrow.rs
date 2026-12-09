//! Owner, borrow and temporary-token bookkeeping for the type checker.
//!
//! These methods decide when a value is moved, when a borrow starts and ends,
//! and how owner state is snapshotted across `if`/`match` branches. They are
//! still methods on `Checker`; they live apart from `lib.rs` because they are a
//! self-contained layer over the checker's owner/borrow stacks.

use super::*;

impl Checker {
    pub(crate) fn release_temporary_borrows(&mut self) {
        let release = {
            let Some(borrows) = self.borrows.last_mut() else {
                return;
            };
            let mut keep = Vec::new();
            let mut release = Vec::new();
            for borrow in borrows.drain(..) {
                if borrow.persistent || borrow.owners > 0 {
                    keep.push(borrow);
                } else {
                    release.push(borrow);
                }
            }
            *borrows = keep;
            release
        };

        for borrow in release {
            self.release_borrow(&borrow);
        }
    }

    pub(crate) fn release_borrow(&mut self, borrow: &BorrowRecord) {
        for scope in self.owners.iter_mut().rev() {
            if let Some(owner) = scope.get_mut(&borrow.target) {
                if borrow.path.is_empty() {
                    match (borrow.mutable, owner.state) {
                        (true, OwnerState::MutBorrowed) => owner.state = OwnerState::Available,
                        (false, OwnerState::Shared(1)) => owner.state = OwnerState::Available,
                        (false, OwnerState::Shared(count)) => {
                            owner.state = OwnerState::Shared(count - 1)
                        }
                        _ => {}
                    }
                } else if borrow.mutable {
                    owner.field_mut.remove(&borrow.path);
                } else if let Some(count) = owner.field_shared.get_mut(&borrow.path) {
                    if *count > 1 {
                        *count -= 1;
                    } else {
                        owner.field_shared.remove(&borrow.path);
                    }
                }
                return;
            }
        }
    }

    pub(crate) fn insert_local(&mut self, name: String, scheme: Scheme) {
        let ty = self.resolve(&scheme.ty);
        let linear = self.is_linear_type(&ty);
        if let Some(owners) = self.owners.last_mut() {
            owners.insert(
                name.clone(),
                OwnedVar {
                    ty,
                    state: OwnerState::Available,
                    linear,
                    span: Span::default(),
                    borrow_token: None,
                    release_at: None,
                    field_shared: HashMap::new(),
                    field_mut: HashSet::new(),
                },
            );
        }
        if let Some(scope) = self.locals.last_mut() {
            scope.insert(name, scheme);
        }
    }

    pub(crate) fn snapshot_owners(&self) -> Vec<HashMap<String, OwnedVar>> {
        self.owners.clone()
    }

    pub(crate) fn restore_owners(&mut self, snapshot: Vec<HashMap<String, OwnedVar>>) {
        self.owners = snapshot;
    }

    pub(crate) fn merge_owner_snapshots(
        &self,
        base: &[HashMap<String, OwnedVar>],
        a: &[HashMap<String, OwnedVar>],
        b: &[HashMap<String, OwnedVar>],
        span: Span,
    ) -> Result<Vec<HashMap<String, OwnedVar>>, TypeError> {
        let mut merged = base.to_vec();

        for (scope_index, scope) in base.iter().enumerate() {
            for (name, owner) in scope {
                let state_a = a
                    .get(scope_index)
                    .and_then(|scope| scope.get(name))
                    .map(|owner| owner.state)
                    .unwrap_or(owner.state);
                let state_b = b
                    .get(scope_index)
                    .and_then(|scope| scope.get(name))
                    .map(|owner| owner.state)
                    .unwrap_or(owner.state);

                let state = if state_a == state_b {
                    state_a
                } else {
                    let moved = state_a == OwnerState::Moved || state_b == OwnerState::Moved;
                    if moved {
                        if owner.linear {
                            return Err(Diagnostic::linearity(
                                format!("linear value `{name}` is not consumed in all branches"),
                                span,
                            ));
                        }
                        OwnerState::Moved
                    } else {
                        // Borrows inside a branch end together with its block.
                        OwnerState::Available
                    }
                };

                if let Some(owner) = merged
                    .get_mut(scope_index)
                    .and_then(|scope| scope.get_mut(name))
                {
                    owner.state = state;
                }
            }
        }

        Ok(merged)
    }

    pub(crate) fn is_linear_type(&self, ty: &Type) -> bool {
        match self.resolve(ty) {
            Type::Linear { .. } => true,
            Type::Adt(name, args) => {
                self.linear_types.contains(&name) || args.iter().any(|arg| self.is_linear_type(arg))
            }
            Type::List(inner) => self.is_linear_type(&inner),
            Type::Tuple(items) => items.iter().any(|item| self.is_linear_type(item)),
            Type::Record { fields, .. } => {
                fields.iter().any(|(_, field)| self.is_linear_type(field))
            }
            _ => false,
        }
    }

    pub(crate) fn is_copy_type(ty: &Type) -> bool {
        match ty {
            Type::Int(_)
            | Type::Float
            | Type::Bool
            | Type::Char
            | Type::Unit
            | Type::Never
            | Type::Ref { .. }
            | Type::Function(_, _)
            // For generic code, M3 assumes Copy behavior for an unknown T.
            | Type::Var(_) => true,
            Type::Adt(name, _)
                if matches!(
                    name.as_str(),
                    "Chan" | "Mutex" | "RwLock" | "Shared" | "TcpListener" | "TcpStream"
                ) =>
            {
                true
            }
            _ => false,
        }
    }

    pub(crate) fn find_owner(&self, name: &str) -> Option<&OwnedVar> {
        self.owners.iter().rev().find_map(|scope| scope.get(name))
    }

    pub(crate) fn find_owner_mut(&mut self, name: &str) -> Option<&mut OwnedVar> {
        self.owners
            .iter_mut()
            .rev()
            .find_map(|scope| scope.get_mut(name))
    }

    pub(crate) fn check_ref_return_block(&self, block: &Block) -> Result<(), TypeError> {
        match block.stmts.last() {
            Some(Stmt::Expr(expr)) => self.ensure_ref_return(expr, expr.span()),
            Some(Stmt::Return {
                value: Some(expr), ..
            }) => self.ensure_ref_return(expr, expr.span()),
            _ => Err(Diagnostic::linearity(
                "a reference return must be a direct ref-parameter expression (M3c)",
                block.span,
            )),
        }
    }

    pub(crate) fn ensure_ref_return(&self, expr: &Expr, span: Span) -> Result<(), TypeError> {
        let return_lifetime = match self.current_return.last().map(|ty| self.resolve(ty)) {
            Some(Type::Ref { lifetime, .. }) => lifetime,
            _ => None,
        };

        if let Expr::Ident(ident) = expr {
            if let Some(param) = self
                .current_ref_params
                .last()
                .and_then(|params| params.iter().find(|param| param.name == ident.name))
            {
                return match (&return_lifetime, &param.lifetime) {
                    (Some(ret), Some(param_life)) if ret == param_life => Ok(()),
                    (Some(ret), Some(param_life)) => Err(Diagnostic::linearity(
                        format!("lifetime mismatch: returning '{ret}, parameter is '{param_life}"),
                        span,
                    )),
                    (Some(ret), None) => Err(Diagnostic::linearity(
                        format!("returning &'{ret} requires an explicit lifetime on the parameter"),
                        span,
                    )),
                    (None, _) => Ok(()),
                };
            }
        }

        Err(Diagnostic::linearity(
            "a reference return is only allowed directly from a ref parameter (M3d)",
            span,
        ))
    }

    pub(crate) fn check_owner_borrow(&self, name: &str, span: Span) -> Result<(), TypeError> {
        let Some(owner) = self.find_owner(name) else {
            return Ok(());
        };
        match owner.state {
            OwnerState::Moved => Err(Diagnostic::linearity(
                format!("value `{name}` has already been moved"),
                span,
            )),
            OwnerState::MutBorrowed => Err(Diagnostic::linearity(
                format!("`{name}` is borrowed as `&mut`"),
                span,
            )),
            OwnerState::Shared(_) if !Self::is_copy_type(&owner.ty) => Err(Diagnostic::linearity(
                format!("cannot move `{name}`: it is borrowed"),
                span,
            )),
            _ => Ok(()),
        }
    }

    pub(crate) fn use_owner(&mut self, name: &str, span: Span) -> Result<(), TypeError> {
        let Some(owner) = self.find_owner_mut(name) else {
            return Ok(());
        };
        match owner.state {
            OwnerState::Moved => Err(Diagnostic::linearity(
                format!("value `{name}` has already been moved"),
                span,
            )),
            OwnerState::MutBorrowed => Err(Diagnostic::linearity(
                format!("`{name}` is borrowed as `&mut`"),
                span,
            )),
            OwnerState::Shared(_) if !Self::is_copy_type(&owner.ty) => Err(Diagnostic::linearity(
                format!("cannot move `{name}`: it is borrowed"),
                span,
            )),
            _ => {
                if !Self::is_copy_type(&owner.ty)
                    && (!owner.field_shared.is_empty() || !owner.field_mut.is_empty())
                {
                    return Err(Diagnostic::linearity(
                        format!("cannot move `{name}`: its fields are borrowed"),
                        span,
                    ));
                }
                if !Self::is_copy_type(&owner.ty) {
                    owner.state = OwnerState::Moved;
                }
                Ok(())
            }
        }
    }
}

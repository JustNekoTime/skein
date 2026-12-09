//! Numeric type inference: reconciling int widths and floats for arithmetic.

use super::*;

impl Checker {
    pub(crate) fn infer_numeric(
        &mut self,
        left: Type,
        right: Type,
        span: Span,
    ) -> Result<Type, TypeError> {
        let left_resolved = self.resolve(&left);
        let right_resolved = self.resolve(&right);

        match (&left_resolved, &right_resolved) {
            (Type::Int(a), Type::Int(b)) if a == b => Ok(Type::Int(*a)),
            (Type::Int(_), Type::Float)
            | (Type::Float, Type::Int(_))
            | (Type::Float, Type::Float) => Ok(Type::Float),
            (Type::Var(_), _) | (_, Type::Var(_)) => {
                self.unify_or(&left, &right, span)?;
                let resolved = self.resolve(&left);
                if matches!(resolved, Type::Var(_)) {
                    self.unify_or(&left, &Type::Int(IntWidth::I64), span)?;
                    Ok(Type::Int(IntWidth::I64))
                } else {
                    Ok(resolved)
                }
            }
            _ => Err(Diagnostic::type_mismatch(
                format!("arithmetic is not applicable to {left_resolved} and {right_resolved}"),
                span,
            )),
        }
    }
}

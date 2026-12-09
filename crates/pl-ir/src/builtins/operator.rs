//! Native lowering for the operator-shaped builtins.
//!
//! `compare` plus the `add`/`sub`/`mul`/`div` shims that feed the binary
//! operator lowering. They live apart from `lower_expr` so the dispatch there
//! stays readable; they are still methods on `FunctionLowerer`.

use super::*;

impl<'a> FunctionLowerer<'a> {
    pub(crate) fn lower_operator_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        if self.signatures.contains_key(name) || self.generic.functions.contains_key(name) {
            return Ok(None);
        }
        if name == "compare" {
            if args.len() != 2 {
                return Err(LowerError::new("compare expects two arguments", span));
            }
            let left = self.lower_expr(&args[0])?;
            let right = self.lower_expr(&args[1])?;
            self.restore_direct_args(args);
            if left.ty == Type::Str && right.ty == Type::Str {
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("compare has no register", span));
                };
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::StrCmp { dst, lhs, rhs });
                return Ok(Some(Value::scalar(Type::Int, dst)));
            }
            if left.ty != right.ty || !matches!(left.ty, Type::Int | Type::Float | Type::Char) {
                return Err(LowerError::new(
                    format!(
                        "compare does not support {} and {}",
                        left.ty.name(),
                        right.ty.name()
                    ),
                    span,
                ));
            }
            let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                return Err(LowerError::new("compare has no register", span));
            };
            let gt = self.alloc_reg(Type::Bool);
            self.emit(Inst::Binary {
                dst: gt,
                op: BinaryOp::Gt,
                lhs,
                rhs,
            });
            let lt = self.alloc_reg(Type::Bool);
            self.emit(Inst::Binary {
                dst: lt,
                op: BinaryOp::Lt,
                lhs,
                rhs,
            });
            let gt_int = self.alloc_reg(Type::Int);
            self.emit(Inst::BoolToInt {
                dst: gt_int,
                src: gt,
            });
            let lt_int = self.alloc_reg(Type::Int);
            self.emit(Inst::BoolToInt {
                dst: lt_int,
                src: lt,
            });
            let dst = self.alloc_reg(Type::Int);
            self.emit(Inst::Binary {
                dst,
                op: BinaryOp::Sub,
                lhs: gt_int,
                rhs: lt_int,
            });
            return Ok(Some(Value::scalar(Type::Int, dst)));
        }
        let op = match name {
            "add" => AstBinOp::Add,
            "sub" => AstBinOp::Sub,
            "mul" => AstBinOp::Mul,
            "div" => AstBinOp::Div,
            _ => return Ok(None),
        };
        if args.len() != 2 {
            return Err(LowerError::new(
                format!("{name} expects two arguments"),
                span,
            ));
        }
        let left = self.lower_expr(&args[0])?;
        let right = self.lower_expr(&args[1])?;
        if left.ty == Type::Bytes || right.ty == Type::Bytes {
            return Ok(Some(self.lower_bytes_binary(op, left, right, span)?));
        }
        if left.ty == Type::Str || right.ty == Type::Str {
            return Ok(Some(self.lower_string_binary(op, left, right, span)?));
        }
        if matches!(left.ty, Type::List(_)) || matches!(right.ty, Type::List(_)) {
            return Ok(Some(self.lower_list_binary(op, left, right, span)?));
        }
        let (op, ty) = binary_type(op, left.ty, right.ty, span)?;
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new(
                format!("{name}: operand has no register"),
                span,
            ));
        };
        let dst = self.alloc_reg(ty);
        self.emit(Inst::Binary { dst, op, lhs, rhs });
        Ok(Some(Value::scalar(ty, dst)))
    }
}

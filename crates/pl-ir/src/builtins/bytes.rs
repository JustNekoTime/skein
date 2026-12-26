//! Native lowering for the Bytes builtins.
//!
//! `bytes_*` accessors plus the byte-oriented IO and OS helpers. They live apart
//! from `lower_expr` so the dispatch there stays readable; they are still
//! methods on `FunctionLowerer`.

use super::*;

impl<'a> FunctionLowerer<'a> {
    pub(crate) fn lower_bytes_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let expect = |args: &[Expr], count: usize| {
            if args.len() != count {
                return Err(LowerError::new(
                    format!("`{name}` expects {count} arguments, got {}", args.len()),
                    span,
                ));
            }
            Ok(())
        };
        match name {
            "bytes_len" => {
                expect(args, 1)?;
                let value = self.lower_ref_arg(&args[0])?;
                if value.ty != Type::Bytes {
                    return Err(LowerError::new("bytes_len expects Bytes", args[0].span()));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Bytes has no register", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::BytesLen { dst, src });
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            "bytes_get" => {
                expect(args, 2)?;
                let value = self.lower_ref_arg(&args[0])?;
                let index = self.lower_expr(&args[1])?;
                if value.ty != Type::Bytes || index.ty != Type::Int {
                    return Err(LowerError::new("bytes_get expects Bytes and Int", span));
                }
                let (Some(src), Some(index)) = (value.reg, index.reg) else {
                    return Err(LowerError::new("bytes_get has no register", span));
                };
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::BytesGet { dst, src, index });
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            "read_stdin_bytes" => {
                expect(args, 0)?;
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::Call {
                    dst: Some(dst),
                    function: "pl_read_stdin".to_string(),
                    args: Vec::new(),
                });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_slice" => {
                expect(args, 3)?;
                let value = self.lower_ref_arg(&args[0])?;
                let start = self.lower_expr(&args[1])?;
                let end = self.lower_expr(&args[2])?;
                if value.ty != Type::Bytes || start.ty != Type::Int || end.ty != Type::Int {
                    return Err(LowerError::new(
                        "bytes_slice expects Bytes, Int and Int",
                        span,
                    ));
                }
                let (Some(src), Some(start), Some(end)) = (value.reg, start.reg, end.reg) else {
                    return Err(LowerError::new("bytes_slice has no register", span));
                };
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::BytesSlice {
                    dst,
                    src,
                    start,
                    end,
                });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_concat" => {
                expect(args, 2)?;
                let left = self.lower_ref_arg(&args[0])?;
                let right = self.lower_ref_arg(&args[1])?;
                if left.ty != Type::Bytes || right.ty != Type::Bytes {
                    return Err(LowerError::new("bytes_concat expects two Bytes", span));
                }
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("bytes_concat has no register", span));
                };
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::BytesConcat { dst, lhs, rhs });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_patch" => {
                expect(args, 3)?;
                let value = self.lower_ref_arg(&args[0])?;
                let offset = self.lower_expr(&args[1])?;
                let replacement = self.lower_expr(&args[2])?;
                if value.ty != Type::Bytes
                    || offset.ty != Type::Int
                    || replacement.ty != Type::Bytes
                {
                    return Err(LowerError::new(
                        "bytes_patch expects Bytes, Int and Bytes",
                        span,
                    ));
                }
                let (Some(src), Some(offset), Some(replacement)) =
                    (value.reg, offset.reg, replacement.reg)
                else {
                    return Err(LowerError::new("bytes_patch has no register", span));
                };
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::BytesPatch {
                    dst,
                    src,
                    offset,
                    replacement,
                });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_to_str" => {
                expect(args, 1)?;
                let value = self.lower_ref_arg(&args[0])?;
                if value.ty != Type::Bytes {
                    return Err(LowerError::new(
                        "bytes_to_str expects Bytes",
                        args[0].span(),
                    ));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Bytes has no register", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::BytesToStr { dst, src });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "read_file" | "read_file_bytes" => {
                expect(args, 1)?;
                let path = self.lower_expr(&args[0])?;
                self.restore_direct_args(args);
                if path.ty != Type::Str {
                    return Err(LowerError::new(
                        format!("{name} expects a Str path"),
                        args[0].span(),
                    ));
                }
                let Some(path) = path.reg else {
                    return Err(LowerError::new("path has no register", args[0].span()));
                };
                let ty = if name == "read_file" {
                    Type::Str
                } else {
                    Type::Bytes
                };
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ReadFile { dst, path });
                Ok(Some(Value::scalar(ty, dst)))
            }
            "append_file_bytes" => {
                expect(args, 2)?;
                let path = self.lower_expr(&args[0])?;
                let content = self.lower_expr(&args[1])?;
                self.restore_direct_args(args);
                let (Some(path_reg), Some(content_reg)) = (path.reg, content.reg) else {
                    return Err(LowerError::new("append_file_bytes has no register", span));
                };
                if path.ty != Type::Str || content.ty != Type::Bytes {
                    return Err(LowerError::new(
                        "append_file_bytes expects a Str path and Bytes",
                        span,
                    ));
                }
                self.emit(Inst::AppendFile {
                    path: path_reg,
                    content: content_reg,
                });
                self.free_temp_value(path)?;
                self.free_consumed_value(content)?;
                Ok(Some(Value::unit()))
            }
            "write_file" | "write_file_bytes" => {
                expect(args, 2)?;
                let path = self.lower_expr(&args[0])?;
                let content = self.lower_expr(&args[1])?;
                self.restore_direct_args(args);
                let expected = if name == "write_file" {
                    Type::Str
                } else {
                    Type::Bytes
                };
                if path.ty != Type::Str || content.ty != expected {
                    return Err(LowerError::new(
                        format!(
                            "{name} expects a Str path and {expected}",
                            expected = expected.name()
                        ),
                        span,
                    ));
                }
                let (Some(path), Some(content)) = (path.reg, content.reg) else {
                    return Err(LowerError::new("write_file has no register", span));
                };
                self.emit(Inst::WriteFile { path, content });
                Ok(Some(Value::unit()))
            }
            "os_raise" => {
                expect(args, 1)?;
                let signal = self.lower_expr(&args[0])?;
                if signal.ty != Type::Int {
                    return Err(LowerError::new(
                        "os_raise expects an Int signal number",
                        args[0].span(),
                    ));
                }
                let Some(signal) = signal.reg else {
                    return Err(LowerError::new("signal has no register", args[0].span()));
                };
                self.emit(Inst::Raise { signal });
                Ok(Some(Value::unit()))
            }
            "os_env" => {
                expect(args, 1)?;
                let name = self.lower_expr(&args[0])?;
                if name.ty != Type::Str {
                    return Err(LowerError::new("os_env expects a Str name", args[0].span()));
                }
                let Some(name) = name.reg else {
                    return Err(LowerError::new("name has no register", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::EnvGet { dst, name });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "file_exists" => {
                expect(args, 1)?;
                let path = self.lower_expr(&args[0])?;
                if path.ty != Type::Str {
                    return Err(LowerError::new(
                        "file_exists expects a Str path",
                        args[0].span(),
                    ));
                }
                let Some(path) = path.reg else {
                    return Err(LowerError::new("path has no register", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::FileExists { dst, path });
                Ok(Some(Value::scalar(Type::Bool, dst)))
            }
            "str_bytes" => {
                expect(args, 1)?;
                let mut value = self.lower_expr(&args[0])?;
                let was_ref = matches!(value.ty, Type::Ref { .. });
                if was_ref {
                    value = self.deref_value(value, args[0].span())?;
                }
                if value.ty != Type::Str {
                    return Err(LowerError::new("str_bytes expects Str", args[0].span()));
                }
                let Some(mut src) = value.reg else {
                    return Err(LowerError::new("Str has no register", args[0].span()));
                };
                // `str_bytes` consumes an owned Str and reuses its allocation as
                // Bytes. If the argument is borrowed (for example `*r` or a
                // field/index load), clone it so the result has independent
                // ownership instead of aliasing the original.
                let borrowed_input = was_ref
                    || (self.borrowed_regs.contains(&src)
                        && !self.moved_loaded_regs.contains_key(&src));
                if borrowed_input {
                    let copied = self.deep_copy_to_heap(value, 0, args[0].span())?;
                    let Some(copied_reg) = copied.reg else {
                        return Err(LowerError::new("Str has no register", args[0].span()));
                    };
                    src = copied_reg;
                } else {
                    // Transfer ownership from a moved boxed/local value.
                    self.moved_loaded_regs.remove(&src);
                }
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::StrBytes { dst, src });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            _ => Ok(None),
        }
    }
}

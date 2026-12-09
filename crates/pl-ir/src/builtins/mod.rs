//! Native lowering for the TCP and file builtins.
//!
//! These are the largest builtin families in `pl-ir`: each one maps a Skein name
//! onto instructions plus runtime stubs. They live apart from `lower_expr` so the
//! dispatch there stays readable; they are still methods on `FunctionLowerer`.

use super::*;

pub(crate) mod bytes;
pub(crate) mod handle;
pub(crate) mod operator;
pub(crate) mod stdlib;
pub(crate) mod unary;

impl<'a> FunctionLowerer<'a> {
    pub(crate) fn lower_tcp_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let result = self.lower_tcp_builtin_inner(name, args, span);
        if result.is_ok() {
            self.restore_direct_args(args);
        }
        result
    }

    fn lower_tcp_builtin_inner(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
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
        match name {
            "tcp_listen" => {
                arity(1)?;
                let addr = self.lower_expr(&args[0])?;
                if addr.ty != Type::Str {
                    return Err(LowerError::new("tcp_listen expects Str", args[0].span()));
                }
                let Some(addr) = addr.reg else {
                    return Err(LowerError::new("address has no register", args[0].span()));
                };
                let fd = self.alloc_reg(Type::Int);
                self.emit(Inst::TcpListen { dst: fd, addr });
                Ok(Some(self.wrap_tcp("TcpListener", fd)))
            }
            "tcp_accept" => {
                arity(1)?;
                let listener = self.lower_expr(&args[0])?;
                let listener = self.tcp_handle(listener, "TcpListener", args[0].span())?;
                let fd = self.alloc_reg(Type::Int);
                self.emit(Inst::TcpAccept { dst: fd, listener });
                Ok(Some(self.wrap_tcp("TcpStream", fd)))
            }
            "tcp_read" => {
                arity(1)?;
                let stream = self.lower_expr(&args[0])?;
                let stream = self.tcp_handle(stream, "TcpStream", args[0].span())?;
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::TcpRead { dst, stream });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "tcp_read_line" => {
                arity(1)?;
                let stream = self.lower_expr(&args[0])?;
                let stream = self.tcp_handle(stream, "TcpStream", args[0].span())?;
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::TcpReadLine { dst, stream });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "tcp_write" => {
                arity(2)?;
                let stream = self.lower_expr(&args[0])?;
                let stream = self.tcp_handle(stream, "TcpStream", args[0].span())?;
                let data = self.lower_expr(&args[1])?;
                if data.ty != Type::Str {
                    return Err(LowerError::new("tcp_write expects Str", args[1].span()));
                }
                let Some(data) = data.reg else {
                    return Err(LowerError::new("data has no register", args[1].span()));
                };
                self.emit(Inst::TcpWrite { stream, data });
                Ok(Some(Value::unit()))
            }
            "tcp_local_addr" => {
                arity(1)?;
                let listener = self.lower_expr(&args[0])?;
                let listener = self.tcp_handle(listener, "TcpListener", args[0].span())?;
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::TcpLocalAddr { dst, listener });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "tcp_close" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let Type::Adt(id) = value.ty else {
                    return Err(LowerError::new("tcp_close expects a TCP handle", span));
                };
                let kind = self.layouts.adts[id.0 as usize].name.clone();
                if kind != "TcpListener" && kind != "TcpStream" {
                    return Err(LowerError::new("tcp_close expects a TCP handle", span));
                }
                let handle = self.tcp_handle(value, &kind, span)?;
                self.emit(Inst::TcpClose { handle });
                Ok(Some(Value::unit()))
            }
            "tcp_listener_nonblocking" | "tcp_stream_nonblocking" => {
                arity(2)?;
                let expected = if name == "tcp_listener_nonblocking" {
                    "TcpListener"
                } else {
                    "TcpStream"
                };
                let value = self.lower_expr(&args[0])?;
                let handle = self.tcp_handle(value, expected, args[0].span())?;
                let flag = self.lower_expr(&args[1])?;
                if flag.ty != Type::Bool {
                    return Err(LowerError::new(
                        format!("{name} expects Bool"),
                        args[1].span(),
                    ));
                }
                let Some(flag) = flag.reg else {
                    return Err(LowerError::new("flag has no register", args[1].span()));
                };
                self.emit(Inst::TcpNonblocking { handle, flag });
                Ok(Some(Value::unit()))
            }
            "tcp_accept_opt" => {
                arity(1)?;
                let listener = self.lower_expr(&args[0])?;
                let listener = self.tcp_handle(listener, "TcpListener", args[0].span())?;
                let fd = self.alloc_reg(Type::Int);
                self.emit(Inst::TcpAcceptOpt { dst: fd, listener });
                let stream = self.wrap_tcp("TcpStream", fd);
                let stream_reg = stream.reg.expect("stream reg");
                let stream_id = self.layouts.intern_tcp_adt("TcpStream");
                let elem = ElemType::Adt(stream_id);
                let id = self.layouts.intern_builtin_adt("Option", vec![elem]);
                let opt = self.alloc_reg(Type::Adt(id));
                let minus_one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: minus_one,
                    value: -1,
                });
                let has = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has,
                    op: BinaryOp::NotEq,
                    lhs: fd,
                    rhs: minus_one,
                });
                let some_label = self.fresh_label();
                let none_label = self.fresh_label();
                let merge = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: has,
                    then_label: some_label,
                    else_label: none_label,
                });
                self.emit(Inst::Label(some_label));
                self.emit(Inst::AdtMake {
                    dst: opt,
                    adt: id,
                    variant: 1,
                    values: vec![stream_reg],
                });
                self.emit(Inst::Jump(merge));
                self.emit(Inst::Label(none_label));
                self.emit(Inst::AdtMake {
                    dst: opt,
                    adt: id,
                    variant: 0,
                    values: Vec::new(),
                });
                self.emit(Inst::Label(merge));
                Ok(Some(Value::scalar(Type::Adt(id), opt)))
            }
            "tcp_read_opt" => {
                arity(1)?;
                let stream = self.lower_expr(&args[0])?;
                let stream = self.tcp_handle(stream, "TcpStream", args[0].span())?;
                let text = self.alloc_reg(Type::Str);
                self.emit(Inst::TcpReadOpt { dst: text, stream });
                let zero = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: zero,
                    value: 0,
                });
                let has = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has,
                    op: BinaryOp::NotEq,
                    lhs: text,
                    rhs: zero,
                });
                let elem = ElemType::Str;
                let id = self.layouts.intern_builtin_adt("Option", vec![elem]);
                let opt = self.alloc_reg(Type::Adt(id));
                let some_label = self.fresh_label();
                let none_label = self.fresh_label();
                let merge = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: has,
                    then_label: some_label,
                    else_label: none_label,
                });
                self.emit(Inst::Label(some_label));
                self.emit(Inst::AdtMake {
                    dst: opt,
                    adt: id,
                    variant: 1,
                    values: vec![text],
                });
                self.emit(Inst::Jump(merge));
                self.emit(Inst::Label(none_label));
                self.emit(Inst::AdtMake {
                    dst: opt,
                    adt: id,
                    variant: 0,
                    values: Vec::new(),
                });
                self.emit(Inst::Label(merge));
                Ok(Some(Value::scalar(Type::Adt(id), opt)))
            }
            _ => Ok(None),
        }
    }

    pub(crate) fn lower_file_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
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
        match name {
            "open" | "create" => {
                arity(1)?;
                let path = self.lower_expr(&args[0])?;
                if path.ty != Type::Str {
                    return Err(LowerError::new("open/create expects a Str path", span));
                }
                let Some(path_reg) = path.reg else {
                    return Err(LowerError::new("path has no register", span));
                };
                let content = self.alloc_reg(Type::Str);
                if name == "open" {
                    self.emit(Inst::ReadFile {
                        dst: content,
                        path: path_reg,
                    });
                } else {
                    self.emit(Inst::ConstStr {
                        dst: content,
                        value: String::new(),
                    });
                }
                Ok(Some(self.make_file(path_reg, content)?))
            }
            "read" => {
                arity(1)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let base = self.file_parts(file, span)?;
                let content = self.file_field_load(base, 0)?;
                Ok(Some(Value::scalar(Type::Str, content)))
            }
            "write" | "append" => {
                arity(2)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let data = self.lower_expr(&args[1])?;
                if data.ty != Type::Str {
                    return Err(LowerError::new("write expects Str", span));
                }
                let base = self.file_parts(file, span)?;
                let Some(data) = data.reg else {
                    return Err(LowerError::new("data has no register", span));
                };
                let content = self.file_field_load(base, 0)?;
                let cursor = self.file_field_load(base, 1)?;
                let content_len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen {
                    dst: content_len,
                    src: content,
                });
                let data_len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen {
                    dst: data_len,
                    src: data,
                });
                let start = if name == "append" {
                    let len = self.alloc_reg(Type::Int);
                    self.emit(Inst::StrLen {
                        dst: len,
                        src: content,
                    });
                    len
                } else {
                    cursor
                };
                let zero = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: zero,
                    value: 0,
                });
                let prefix = self.alloc_reg(Type::Str);
                self.emit(Inst::StrSlice {
                    dst: prefix,
                    src: content,
                    start: zero,
                    end: start,
                });
                let end = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: end,
                    op: BinaryOp::Add,
                    lhs: start,
                    rhs: data_len,
                });
                let suffix = self.alloc_reg(Type::Str);
                let has_suffix = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has_suffix,
                    op: BinaryOp::Lt,
                    lhs: end,
                    rhs: content_len,
                });
                let suffix_label = self.fresh_label();
                let empty_label = self.fresh_label();
                let merge = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: has_suffix,
                    then_label: suffix_label,
                    else_label: empty_label,
                });
                self.emit(Inst::Label(suffix_label));
                self.emit(Inst::StrSlice {
                    dst: suffix,
                    src: content,
                    start: end,
                    end: content_len,
                });
                self.emit(Inst::Jump(merge));
                self.emit(Inst::Label(empty_label));
                self.emit(Inst::ConstStr {
                    dst: suffix,
                    value: String::new(),
                });
                self.emit(Inst::Label(merge));
                let with_data = self.alloc_reg(Type::Str);
                self.emit(Inst::StrConcat {
                    dst: with_data,
                    lhs: prefix,
                    rhs: data,
                });
                let new_content = self.alloc_reg(Type::Str);
                self.emit(Inst::StrConcat {
                    dst: new_content,
                    lhs: with_data,
                    rhs: suffix,
                });
                self.file_field_store(base, 0, new_content);
                self.file_field_store(base, 1, end);
                let dirty = self.alloc_reg(Type::Bool);
                self.emit(Inst::ConstBool {
                    dst: dirty,
                    value: true,
                });
                self.file_field_store(base, 2, dirty);
                Ok(Some(Value::unit()))
            }
            "read_line" => {
                arity(1)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let base = self.file_parts(file, span)?;
                let content = self.file_field_load(base, 0)?;
                let cursor = self.file_field_load(base, 1)?;
                let content_len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen {
                    dst: content_len,
                    src: content,
                });
                let newline = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: newline,
                    value: 10,
                });
                let found = self.alloc_reg(Type::Int);
                self.emit(Inst::StrFind {
                    dst: found,
                    src: content,
                    start: cursor,
                    needle: newline,
                });
                let minus_one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: minus_one,
                    value: -1,
                });
                let has_line = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has_line,
                    op: BinaryOp::NotEq,
                    lhs: found,
                    rhs: minus_one,
                });
                let found_label = self.fresh_label();
                let eof_label = self.fresh_label();
                let merge = self.fresh_label();
                let line_end = self.alloc_reg(Type::Int);
                let next_cursor = self.alloc_reg(Type::Int);
                self.emit(Inst::BrIf {
                    cond: has_line,
                    then_label: found_label,
                    else_label: eof_label,
                });
                self.emit(Inst::Label(found_label));
                self.emit(Inst::Copy {
                    dst: line_end,
                    src: found,
                });
                let one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt { dst: one, value: 1 });
                self.emit(Inst::Binary {
                    dst: next_cursor,
                    op: BinaryOp::Add,
                    lhs: found,
                    rhs: one,
                });
                self.emit(Inst::Jump(merge));
                self.emit(Inst::Label(eof_label));
                self.emit(Inst::Copy {
                    dst: line_end,
                    src: content_len,
                });
                self.emit(Inst::Copy {
                    dst: next_cursor,
                    src: content_len,
                });
                self.emit(Inst::Label(merge));
                let line = self.alloc_reg(Type::Str);
                self.emit(Inst::StrSlice {
                    dst: line,
                    src: content,
                    start: cursor,
                    end: line_end,
                });
                self.file_field_store(base, 1, next_cursor);
                Ok(Some(Value::scalar(Type::Str, line)))
            }
            "read_bytes" => {
                arity(2)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let count = self.lower_expr(&args[1])?;
                if count.ty != Type::Int {
                    return Err(LowerError::new("read_bytes expects Int", span));
                }
                let base = self.file_parts(file, span)?;
                let Some(count) = count.reg else {
                    return Err(LowerError::new("count has no register", span));
                };
                let content = self.file_field_load(base, 0)?;
                let cursor = self.file_field_load(base, 1)?;
                let content_len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen {
                    dst: content_len,
                    src: content,
                });
                let end = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: end,
                    op: BinaryOp::Add,
                    lhs: cursor,
                    rhs: count,
                });
                let too_far = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: too_far,
                    op: BinaryOp::Gt,
                    lhs: end,
                    rhs: content_len,
                });
                let clamp = self.fresh_label();
                let merge = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: too_far,
                    then_label: clamp,
                    else_label: merge,
                });
                self.emit(Inst::Label(clamp));
                self.emit(Inst::Copy {
                    dst: end,
                    src: content_len,
                });
                self.emit(Inst::Label(merge));
                let chunk = self.alloc_reg(Type::Str);
                self.emit(Inst::StrSlice {
                    dst: chunk,
                    src: content,
                    start: cursor,
                    end,
                });
                self.file_field_store(base, 1, end);
                Ok(Some(Value::scalar(Type::Str, chunk)))
            }
            "seek" => {
                arity(2)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let position = self.lower_expr(&args[1])?;
                if position.ty != Type::Int {
                    return Err(LowerError::new("seek expects Int", span));
                }
                let base = self.file_parts(file, span)?;
                let Some(position) = position.reg else {
                    return Err(LowerError::new("position has no register", span));
                };
                self.file_field_store(base, 1, position);
                Ok(Some(Value::unit()))
            }
            "truncate" => {
                arity(1)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let base = self.file_parts(file, span)?;
                let content = self.file_field_load(base, 0)?;
                let cursor = self.file_field_load(base, 1)?;
                let zero = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: zero,
                    value: 0,
                });
                let truncated = self.alloc_reg(Type::Str);
                self.emit(Inst::StrSlice {
                    dst: truncated,
                    src: content,
                    start: zero,
                    end: cursor,
                });
                self.file_field_store(base, 0, truncated);
                let dirty = self.alloc_reg(Type::Bool);
                self.emit(Inst::ConstBool {
                    dst: dirty,
                    value: true,
                });
                self.file_field_store(base, 2, dirty);
                Ok(Some(Value::unit()))
            }
            "close" => {
                arity(1)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let base = self.file_parts(file, span)?;
                let content = self.file_field_load(base, 0)?;
                let path = self.file_field_load(base, 3)?;
                self.emit(Inst::WriteFile { path, content });
                Ok(Some(Value::unit()))
            }
            _ => Ok(None),
        }
    }
}

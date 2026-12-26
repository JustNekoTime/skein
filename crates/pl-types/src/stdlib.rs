//! Installs the standard-library signatures into the checker's globals.
//!
//! `install_builtins` registers every builtin function, recording how its
//! type is built from fresh type variables, together with the trait bounds
//! the checker expects on those arguments.

use super::*;

impl Checker {
    pub(crate) fn install_builtins(&mut self) {
        self.install_poly("println", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Unit))
        });
        self.install_poly("print", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Unit))
        });
        self.install_poly("len", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Int(IntWidth::I64)))
        });
        self.install_poly("clone", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Var(vars[0])))
        });
        self.install_poly("each", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Unit)),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("cancel", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("Task".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("chan", 1, |_, vars| {
            Type::Function(
                Vec::new(),
                Box::new(Type::Adt("Chan".into(), vec![Type::Var(vars[0])])),
            )
        });
        self.install_poly("send", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::Adt("Chan".into(), vec![Type::Var(vars[0])]),
                    Type::Var(vars[0]),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("recv", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("Chan".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("mutex", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0])],
                Box::new(Type::Adt("Mutex".into(), vec![Type::Var(vars[0])])),
            )
        });
        self.install_poly("mutex_get", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("Mutex".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("mutex_set", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::Adt("Mutex".into(), vec![Type::Var(vars[0])]),
                    Type::Var(vars[0]),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("mutex_update", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::Adt("Mutex".into(), vec![Type::Var(vars[0])]),
                    Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Var(vars[0]))),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("rwlock", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0])],
                Box::new(Type::Adt("RwLock".into(), vec![Type::Var(vars[0])])),
            )
        });
        self.install_poly("rw_read", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("RwLock".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("rw_write", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::Adt("RwLock".into(), vec![Type::Var(vars[0])]),
                    Type::Var(vars[0]),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("shared", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0])],
                Box::new(Type::Adt("Shared".into(), vec![Type::Var(vars[0])])),
            )
        });
        self.install_poly("shared_get", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("Shared".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Var(vars[0])),
            )
        });
        for (name, params, ret) in [
            (
                "tcp_listen",
                vec![Type::Str],
                Type::Adt("TcpListener".into(), Vec::new()),
            ),
            (
                "tcp_accept",
                vec![Type::Adt("TcpListener".into(), Vec::new())],
                Type::Adt("TcpStream".into(), Vec::new()),
            ),
            (
                "tcp_read",
                vec![Type::Adt("TcpStream".into(), Vec::new())],
                Type::Str,
            ),
            (
                "tcp_read_line",
                vec![Type::Adt("TcpStream".into(), Vec::new())],
                Type::Str,
            ),
            (
                "tcp_write",
                vec![Type::Adt("TcpStream".into(), Vec::new()), Type::Str],
                Type::Unit,
            ),
            (
                "tcp_local_addr",
                vec![Type::Adt("TcpListener".into(), Vec::new())],
                Type::Str,
            ),
            (
                "tcp_listener_nonblocking",
                vec![Type::Adt("TcpListener".into(), Vec::new()), Type::Bool],
                Type::Unit,
            ),
            (
                "tcp_stream_nonblocking",
                vec![Type::Adt("TcpStream".into(), Vec::new()), Type::Bool],
                Type::Unit,
            ),
            (
                "tcp_accept_opt",
                vec![Type::Adt("TcpListener".into(), Vec::new())],
                Type::Adt(
                    "Option".into(),
                    vec![Type::Adt("TcpStream".into(), Vec::new())],
                ),
            ),
            (
                "tcp_read_opt",
                vec![Type::Adt("TcpStream".into(), Vec::new())],
                Type::Adt("Option".into(), vec![Type::Str]),
            ),
            ("os_env", vec![Type::Str], Type::Str),
        ] {
            self.install_poly(name, 0, |_, _| {
                Type::Function(params.clone(), Box::new(ret.clone()))
            });
        }
        self.install_poly("tcp_close", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Unit))
        });
        self.install_poly("map", 2, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Var(vars[1]))),
                ],
                Box::new(Type::List(Box::new(Type::Var(vars[1])))),
            )
        });
        self.install_poly("where", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Bool)),
                ],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        // `filter` is an alias of `where`; add it separately with the same type.
        if let Some(where_scheme) = self.globals.get("where").cloned() {
            self.globals.insert("filter".into(), where_scheme);
        }
        self.install_poly("fold", 2, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Var(vars[1]),
                    Type::Function(
                        vec![Type::Var(vars[1]), Type::Var(vars[0])],
                        Box::new(Type::Var(vars[1])),
                    ),
                ],
                Box::new(Type::Var(vars[1])),
            )
        });
        self.install_poly("sum", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0])))],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("sum", vec![(0, vec!["Sum"])]);
        self.install_poly("odd", 0, |_, _| {
            Type::Function(vec![Type::Int(IntWidth::I64)], Box::new(Type::Bool))
        });
        self.install_poly("even", 0, |_, _| {
            Type::Function(vec![Type::Int(IntWidth::I64)], Box::new(Type::Bool))
        });
        self.install_poly("push", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0]))), Type::Var(vars[0])],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        self.install_poly("range", 0, |_, _| {
            Type::Function(
                vec![Type::Int(IntWidth::I64), Type::Int(IntWidth::I64)],
                Box::new(Type::List(Box::new(Type::Int(IntWidth::I64)))),
            )
        });
        self.install_poly("str", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Str))
        });
        if let Some(str_scheme) = self.globals.get("str").cloned() {
            self.globals.insert("show".into(), str_scheme);
        }
        self.install_poly("int", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Int(IntWidth::I64)))
        });
        self.set_bounds("int", vec![(0, vec!["ToInt"])]);
        self.install_poly("float", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Float))
        });
        self.set_bounds("float", vec![(0, vec!["ToFloat"])]);
        self.install_poly("head", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0])))],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("last", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0])))],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("reverse", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0])))],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        self.install_poly("take", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Int(IntWidth::I64),
                ],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        self.install_poly("drop", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Int(IntWidth::I64),
                ],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        self.install_poly("join", 0, |_, _| {
            Type::Function(
                vec![Type::List(Box::new(Type::Str)), Type::Str],
                Box::new(Type::Str),
            )
        });
        self.install_poly("chars", 0, |_, _| {
            Type::Function(
                vec![Type::Ref {
                    mutable: false,
                    lifetime: None,
                    inner: Box::new(Type::Str),
                }],
                Box::new(Type::List(Box::new(Type::Char))),
            )
        });
        self.install_poly("sleep", 0, |_, _| {
            Type::Function(vec![Type::Int(IntWidth::I64)], Box::new(Type::Unit))
        });
        self.install_poly("assert", 0, |_, _| {
            Type::Function(vec![Type::Bool], Box::new(Type::Unit))
        });
        self.install_poly("panic", 0, |_, _| {
            Type::Function(vec![Type::Str], Box::new(Type::Never))
        });
        self.install_poly("exit", 0, |_, _| {
            Type::Function(vec![Type::Int(IntWidth::I64)], Box::new(Type::Never))
        });
        self.install_poly("assert_eq", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("min", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("max", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("abs", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Var(vars[0])))
        });
        self.set_bounds("abs", vec![(0, vec!["Num"])]);
        self.install_poly("type_of", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Str))
        });

        let shared = |inner: Type| Type::Ref {
            mutable: false,
            lifetime: None,
            inner: Box::new(inner),
        };
        let i64_ty = || Type::Int(IntWidth::I64);
        let fixed: Vec<(&str, Vec<Type>, Type)> = vec![
            ("read_file_bytes", vec![Type::Str], Type::Bytes),
            ("read_stdin_bytes", vec![], Type::Bytes),
            ("write_file_bytes", vec![Type::Str, Type::Bytes], Type::Unit),
            (
                "append_file_bytes",
                vec![Type::Str, Type::Bytes],
                Type::Unit,
            ),
            ("read_file", vec![Type::Str], Type::Str),
            ("write_file", vec![Type::Str, Type::Str], Type::Unit),
            ("file_exists", vec![Type::Str], Type::Bool),
            ("os_env", vec![Type::Str], Type::Str),
            ("os_raise", vec![i64_ty()], Type::Unit),
            ("bytes_len", vec![shared(Type::Bytes)], i64_ty()),
            ("bytes_get", vec![shared(Type::Bytes), i64_ty()], i64_ty()),
            (
                "bytes_slice",
                vec![shared(Type::Bytes), i64_ty(), i64_ty()],
                Type::Bytes,
            ),
            (
                "bytes_concat",
                vec![shared(Type::Bytes), shared(Type::Bytes)],
                Type::Bytes,
            ),
            (
                "bytes_patch",
                vec![shared(Type::Bytes), i64_ty(), Type::Bytes],
                Type::Bytes,
            ),
            ("bytes_to_str", vec![shared(Type::Bytes)], Type::Str),
            ("str_bytes", vec![Type::Str], Type::Bytes),
            ("read_u32_le", vec![shared(Type::Bytes), i64_ty()], i64_ty()),
            (
                "write_u32_le",
                vec![shared(Type::Bytes), i64_ty(), i64_ty()],
                Type::Bytes,
            ),
            ("read_u64_le", vec![shared(Type::Bytes), i64_ty()], i64_ty()),
            (
                "write_u64_le",
                vec![shared(Type::Bytes), i64_ty(), i64_ty()],
                Type::Bytes,
            ),
            (
                "elf_section_offset",
                vec![shared(Type::Bytes), shared(Type::Str)],
                i64_ty(),
            ),
            (
                "elf_section_size",
                vec![shared(Type::Bytes), shared(Type::Str)],
                i64_ty(),
            ),
            (
                "elf_section_addr",
                vec![shared(Type::Bytes), shared(Type::Str)],
                i64_ty(),
            ),
            ("elf_is_valid", vec![shared(Type::Bytes)], Type::Bool),
            (
                "elf_section_exists",
                vec![shared(Type::Bytes), shared(Type::Str)],
                Type::Bool,
            ),
            (
                "split",
                vec![shared(Type::Str), Type::Str],
                Type::List(Box::new(Type::Str)),
            ),
            ("trim", vec![shared(Type::Str)], Type::Str),
            (
                "starts_with",
                vec![shared(Type::Str), Type::Str],
                Type::Bool,
            ),
            ("ends_with", vec![shared(Type::Str), Type::Str], Type::Bool),
            (
                "replace",
                vec![shared(Type::Str), Type::Str, Type::Str],
                Type::Str,
            ),
            (
                "slice",
                vec![shared(Type::Str), i64_ty(), i64_ty()],
                Type::Str,
            ),
            ("parse_int", vec![shared(Type::Str)], i64_ty()),
            ("parse_float", vec![shared(Type::Str)], Type::Float),
            (
                "split_whitespace",
                vec![shared(Type::Str)],
                Type::List(Box::new(Type::Str)),
            ),
            ("fmt_hex", vec![i64_ty()], Type::Str),
            ("fmt_bin", vec![i64_ty()], Type::Str),
            ("fmt_fixed", vec![Type::Float, i64_ty()], Type::Str),
        ];
        for (name, params, ret) in fixed {
            self.install_poly(name, 0, |_, _| {
                Type::Function(params.clone(), Box::new(ret.clone()))
            });
        }

        self.install_poly("open", 0, |_, _| {
            Type::Function(
                vec![Type::Str],
                Box::new(Type::Adt("File".into(), Vec::new())),
            )
        });
        self.install_poly("read", 0, |_, _| {
            Type::Function(
                vec![Type::Ref {
                    mutable: false,
                    lifetime: None,
                    inner: Box::new(Type::Adt("File".into(), Vec::new())),
                }],
                Box::new(Type::Str),
            )
        });
        self.install_poly("create", 0, |_, _| {
            Type::Function(
                vec![Type::Str],
                Box::new(Type::Adt("File".into(), Vec::new())),
            )
        });
        self.install_poly("write", 0, |_, _| {
            Type::Function(
                vec![
                    Type::Ref {
                        mutable: true,
                        lifetime: None,
                        inner: Box::new(Type::Adt("File".into(), Vec::new())),
                    },
                    Type::Str,
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("read_line", 0, |_, _| {
            Type::Function(
                vec![Type::Ref {
                    mutable: true,
                    lifetime: None,
                    inner: Box::new(Type::Adt("File".into(), Vec::new())),
                }],
                Box::new(Type::Str),
            )
        });
        self.install_poly("read_bytes", 0, |_, _| {
            Type::Function(
                vec![
                    Type::Ref {
                        mutable: true,
                        lifetime: None,
                        inner: Box::new(Type::Adt("File".into(), Vec::new())),
                    },
                    Type::Int(IntWidth::I64),
                ],
                Box::new(Type::Str),
            )
        });
        self.install_poly("seek", 0, |_, _| {
            Type::Function(
                vec![
                    Type::Ref {
                        mutable: true,
                        lifetime: None,
                        inner: Box::new(Type::Adt("File".into(), Vec::new())),
                    },
                    Type::Int(IntWidth::I64),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("truncate", 0, |_, _| {
            Type::Function(
                vec![Type::Ref {
                    mutable: true,
                    lifetime: None,
                    inner: Box::new(Type::Adt("File".into(), Vec::new())),
                }],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("append", 0, |_, _| {
            Type::Function(
                vec![
                    Type::Ref {
                        mutable: true,
                        lifetime: None,
                        inner: Box::new(Type::Adt("File".into(), Vec::new())),
                    },
                    Type::Str,
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("close", 0, |_, _| {
            Type::Function(
                vec![Type::Adt("File".into(), Vec::new())],
                Box::new(Type::Unit),
            )
        });

        // Built-in traits: methods and bounds.
        self.install_poly("eq", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Bool),
            )
        });
        self.set_bounds("eq", vec![(0, vec!["Eq"])]);

        self.install_poly("compare", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Int(IntWidth::I64)),
            )
        });
        self.set_bounds("compare", vec![(0, vec!["Ord"])]);

        self.install_poly("add", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("add", vec![(0, vec!["Add"])]);

        self.install_poly("sub", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("sub", vec![(0, vec!["Sub"])]);

        self.install_poly("mul", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("mul", vec![(0, vec!["Mul"])]);

        self.install_poly("div", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("div", vec![(0, vec!["Div"])]);

        self.set_bounds("assert_eq", vec![(0, vec!["Eq"])]);
        self.set_bounds("min", vec![(0, vec!["Ord"])]);
        self.set_bounds("max", vec![(0, vec!["Ord"])]);
        self.set_bounds("str", vec![(0, vec!["Show"])]);
        self.set_bounds("show", vec![(0, vec!["Show"])]);
    }
}

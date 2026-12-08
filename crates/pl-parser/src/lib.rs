//! Recursive descent parser for Skein.
//!
//! Currently the language core is supported: functions, `let`, expressions,
//! pipelines, sections, lambdas, lists, records, `match`, types and modules.
//! Logical declarations (`rel`, `fact`, `table`) are supported as well.

use pl_ast::*;
use pl_diagnostics::Diagnostic;
use pl_lexer::{Span, Token, TokenKind};

/// The parser's diagnostic type (shared struct, `SKN0002`).
pub type ParseError = pl_diagnostics::Diagnostic;

pub fn parse(tokens: Vec<Token>) -> Result<Program, ParseError> {
    Parser::new(tokens).parse_program()
}

pub fn parse_source(src: &str) -> Result<Program, ParseError> {
    let tokens = pl_lexer::tokenize(src).map_err(|error| Diagnostic {
        message: error.message,
        span: error.span,
        code: error.code,
    })?;
    parse(tokens)
}

/// Parse a program, collecting independent declaration errors.
/// After an error the parser synchronizes on the next item line.
/// Parse a standalone expression. This is used for data files such as
/// `skein.skn`, where the whole file is a single record or list literal.
pub fn parse_expression_source(src: &str) -> Result<Expr, ParseError> {
    let tokens = pl_lexer::tokenize(src).map_err(|error| Diagnostic {
        message: error.message,
        span: error.span,
        code: error.code,
    })?;
    let mut parser = Parser::new(tokens);
    parser.skip_newlines();
    let expr = parser.parse_expr()?;
    parser.skip_newlines();
    if !matches!(parser.peek(), TokenKind::Eof) {
        return Err(parser.error("expected the end of the file after the expression"));
    }
    Ok(expr)
}

pub fn parse_source_all(src: &str) -> (Option<Program>, Vec<ParseError>) {
    let tokens = match pl_lexer::tokenize(src) {
        Ok(tokens) => tokens,
        Err(error) => {
            return (
                None,
                vec![Diagnostic {
                    message: error.message,
                    span: error.span,
                    code: error.code,
                }],
            );
        }
    };
    let (program, errors) = Parser::new(tokens).parse_program_all();
    (Some(program), errors)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        debug_assert!(!tokens.is_empty());
        Self { tokens, pos: 0 }
    }

    // ------------------------------------------------------------------
    // Tokens
    // ------------------------------------------------------------------

    fn peek(&self) -> &TokenKind {
        &self.tokens[self.pos].kind
    }

    fn peek_span(&self) -> Span {
        self.tokens[self.pos].span
    }

    fn peek_at(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.pos + offset).map(|token| &token.kind)
    }

    fn peek_at_is(&self, offset: usize, kind: &TokenKind) -> bool {
        self.peek_at(offset)
            .is_some_and(|candidate| candidate.same_variant(kind))
    }

    fn check(&self, kind: &TokenKind) -> bool {
        self.peek().same_variant(kind)
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if !matches!(token.kind, TokenKind::Eof) {
            self.pos += 1;
        }
        token
    }

    fn eat(&mut self, kind: &TokenKind) -> Option<Token> {
        if self.check(kind) {
            Some(self.bump())
        } else {
            None
        }
    }

    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<Token, ParseError> {
        if self.check(kind) {
            Ok(self.bump())
        } else {
            Err(self.error(format!("expected {what}, found {}", self.peek().describe())))
        }
    }

    fn expect_ident(&mut self, what: &str) -> Result<Ident, ParseError> {
        let token = self.tokens[self.pos].clone();
        match token.kind {
            TokenKind::Ident(name) => {
                self.bump();
                Ok(Ident::new(name, token.span))
            }
            other => Err(Diagnostic::parse(
                format!("expected {what}, found {}", other.describe()),
                token.span,
            )),
        }
    }

    fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::parse(message, self.peek_span())
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(), TokenKind::Newline) {
            self.bump();
        }
    }

    fn skip_separators(&mut self) {
        while matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon) {
            self.bump();
        }
    }

    fn is_ident(&self) -> bool {
        matches!(self.peek(), TokenKind::Ident(_))
    }

    // ------------------------------------------------------------------
    // Program and declarations
    // ------------------------------------------------------------------

    fn parse_program_all(&mut self) -> (Program, Vec<ParseError>) {
        let start = self.peek_span().start;
        let mut items = Vec::new();
        let mut errors = Vec::new();

        loop {
            self.skip_separators();
            if self.check(&TokenKind::Eof) {
                break;
            }
            match self.parse_item() {
                Ok(item) => {
                    items.push(item);
                    if !self.check(&TokenKind::Eof)
                        && !matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon)
                    {
                        errors.push(self.error("expected a newline or `;` between declarations"));
                        self.recover_to_item();
                    }
                }
                Err(error) => {
                    errors.push(error);
                    self.recover_to_item();
                }
            }
        }

        let end = self.peek_span().end;
        (
            Program {
                items,
                span: Span::new(start, end),
            },
            errors,
        )
    }

    fn recover_to_item(&mut self) {
        loop {
            if self.check(&TokenKind::Eof) {
                return;
            }
            if matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon) {
                self.bump();
                self.skip_separators();
                if self.at_item_start() {
                    return;
                }
                continue;
            }
            self.bump();
        }
    }

    fn at_item_start(&self) -> bool {
        matches!(
            self.peek(),
            TokenKind::Fn
                | TokenKind::Async
                | TokenKind::Type
                | TokenKind::Trait
                | TokenKind::Impl
                | TokenKind::Mod
                | TokenKind::Use
                | TokenKind::Rel
                | TokenKind::Fact
                | TokenKind::Table
                | TokenKind::Linear
                | TokenKind::Pub
                | TokenKind::Eof
        )
    }

    fn parse_attributes(&mut self) -> Result<Vec<Attribute>, ParseError> {
        let mut attributes = Vec::new();
        while self.eat(&TokenKind::At).is_some() {
            let name = self.expect_ident("attribute name after `@`")?;
            let span = name.span;
            attributes.push(Attribute { name, span });
            self.skip_newlines();
        }
        Ok(attributes)
    }

    fn parse_program(&mut self) -> Result<Program, ParseError> {
        let start = self.peek_span().start;
        let mut items = Vec::new();

        loop {
            self.skip_separators();
            if self.check(&TokenKind::Eof) {
                break;
            }

            items.push(self.parse_item()?);

            if !self.check(&TokenKind::Eof)
                && !matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon)
            {
                return Err(self.error("expected a newline or `;` between declarations"));
            }
        }

        let end = self.peek_span().end;
        Ok(Program {
            items,
            span: Span::new(start, end),
        })
    }

    fn parse_item(&mut self) -> Result<Item, ParseError> {
        let start = self.peek_span().start;
        let mut attributes = self.parse_attributes()?;
        let is_pub = self.eat(&TokenKind::Pub).is_some();
        if is_pub {
            self.skip_newlines();
            attributes.extend(self.parse_attributes()?);
        }
        if !attributes.is_empty()
            && !matches!(
                self.peek(),
                TokenKind::Fn | TokenKind::Async | TokenKind::Type | TokenKind::Linear
            )
        {
            return Err(
                self.error("attributes `@send`/`@sync` are only supported on functions and types")
            );
        }

        if self.eat(&TokenKind::Linear).is_some() {
            if !self.check(&TokenKind::Type) {
                return Err(self.error("`linear` is only allowed before `type`"));
            }
            return self.parse_type_decl(start, is_pub, true, attributes);
        }

        match self.peek() {
            TokenKind::Fn => self.parse_fn(start, is_pub, false, attributes),
            TokenKind::Async => {
                self.bump();
                self.skip_newlines();
                if !self.check(&TokenKind::Fn) {
                    return Err(self.error("`async` is only allowed before `fn`"));
                }
                self.parse_fn(start, is_pub, true, attributes)
            }
            TokenKind::Type => self.parse_type_decl(start, is_pub, false, attributes),
            TokenKind::Trait => self.parse_trait(start, is_pub),
            TokenKind::Impl => self.parse_impl(start),
            TokenKind::Mod => self.parse_mod(start, is_pub),
            TokenKind::Use => self.parse_use(start),
            TokenKind::Rel => self.parse_rel(start, is_pub),
            TokenKind::Fact => self.parse_fact(start),
            TokenKind::Table => self.parse_table(start),
            other => Err(self.error(format!(
                "expected a declaration, found {}",
                other.describe()
            ))),
        }
    }

    fn parse_rel(&mut self, start: usize, is_pub: bool) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Rel, "`rel`")?;
        let name = self.expect_ident("relation name")?;
        self.skip_newlines();
        self.expect(&TokenKind::LParen, "`(` after relation name")?;
        self.skip_newlines();

        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                let param_start = self.peek_span().start;
                let named = matches!(self.peek(), TokenKind::Ident(_))
                    && self.token_at_is(self.pos + 1, &TokenKind::Colon);
                let (param_name, ty) = if named {
                    let name = self.expect_ident("relation parameter name")?;
                    self.expect(&TokenKind::Colon, "`:` after parameter name")?;
                    self.skip_newlines();
                    (Some(name), self.parse_type()?)
                } else {
                    (None, self.parse_type()?)
                };
                let span = Span::new(param_start, ty.span().end);
                params.push(LogicParam {
                    name: param_name,
                    ty,
                    span,
                });
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
                self.skip_newlines();
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }
        let close = self.expect(&TokenKind::RParen, "`)` after relation parameters")?;

        let saved = self.pos;
        self.skip_newlines();
        let mut clauses = Vec::new();
        let mut end = close.span.end;
        if self.check(&TokenKind::LBrace) {
            self.bump();
            loop {
                self.skip_separators();
                if self.check(&TokenKind::RBrace) {
                    break;
                }
                if self.check(&TokenKind::Eof) {
                    return Err(self.error("unterminated relation: expected `}`"));
                }
                clauses.push(self.parse_logic_goal()?);
                if !self.check(&TokenKind::RBrace)
                    && !matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon)
                {
                    return Err(self.error("expected a newline or `}` between clauses"));
                }
            }
            let close = self.expect(&TokenKind::RBrace, "`}` at the end of the relation")?;
            end = close.span.end;
            if !clauses.is_empty() {
                if let Some(param) = params.iter().find(|param| param.name.is_none()) {
                    return Err(Diagnostic::parse(
                        "relation clauses require named parameters (`Name: Type`)",
                        param.span,
                    ));
                }
            }
        } else {
            self.pos = saved;
        }
        Ok(Item::Rel(RelDecl {
            is_pub,
            name,
            params,
            clauses,
            span: Span::new(start, end),
        }))
    }

    fn parse_fact(&mut self, start: usize) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Fact, "`fact`")?;
        let name = self.expect_ident("fact name")?;
        let mut args = Vec::new();
        let mut end = name.span.end;
        if self.eat(&TokenKind::LParen).is_some() {
            self.skip_newlines();
            if !self.check(&TokenKind::RParen) {
                loop {
                    args.push(self.parse_logic_term()?);
                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                    self.skip_newlines();
                }
            }
            let close = self.expect(&TokenKind::RParen, "`)` after fact")?;
            end = close.span.end;
        }
        Ok(Item::Fact(FactDecl {
            name,
            args,
            span: Span::new(start, end),
        }))
    }

    fn parse_table(&mut self, start: usize) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Table, "`table`")?;
        let name = self.expect_ident("table name")?;
        self.expect(&TokenKind::Slash, "`/` after table name")?;
        let token = self.tokens[self.pos].clone();
        let TokenKind::Int(arity) = token.kind else {
            return Err(self.error("expected table arity after `/`"));
        };
        self.bump();
        if arity < 0 {
            return Err(Diagnostic::parse("arity cannot be negative", token.span));
        }
        Ok(Item::Table(TableDecl {
            name,
            arity: arity as usize,
            span: Span::new(start, token.span.end),
        }))
    }

    fn parse_logic_term(&mut self) -> Result<LogicTerm, ParseError> {
        self.skip_newlines();
        let token = self.tokens[self.pos].clone();
        match token.kind {
            TokenKind::Question => {
                self.bump();
                let ident = self.expect_ident("logic variable name after `?`")?;
                Ok(LogicTerm::Var {
                    name: ident.name,
                    query: true,
                    span: token.span.join(ident.span),
                })
            }
            TokenKind::Ident(name) => {
                self.bump();
                let span = token.span;
                if name
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_uppercase())
                {
                    Ok(LogicTerm::Var {
                        name,
                        query: false,
                        span,
                    })
                } else {
                    Ok(LogicTerm::Atom { name, span })
                }
            }
            TokenKind::Int(value) => {
                self.bump();
                Ok(LogicTerm::Int {
                    value,
                    span: token.span,
                })
            }
            TokenKind::IntSuffixed(value, _) => {
                self.bump();
                Ok(LogicTerm::Int {
                    value,
                    span: token.span,
                })
            }
            TokenKind::Float(value) | TokenKind::FloatSuffixed(value, _) => {
                self.bump();
                Ok(LogicTerm::Float {
                    value,
                    span: token.span,
                })
            }
            TokenKind::Str(value) => {
                self.bump();
                Ok(LogicTerm::Str {
                    value,
                    span: token.span,
                })
            }
            TokenKind::True | TokenKind::False => {
                self.bump();
                Ok(LogicTerm::Bool {
                    value: matches!(token.kind, TokenKind::True),
                    span: token.span,
                })
            }
            TokenKind::Minus => {
                self.bump();
                let value = self.parse_logic_term()?;
                if let LogicTerm::Int { value, span } = value {
                    Ok(LogicTerm::Int {
                        value: -value,
                        span: token.span.join(span),
                    })
                } else {
                    Err(self.error("expected a number after `-` in a logic term"))
                }
            }
            TokenKind::LParen => {
                self.bump();
                if self.eat(&TokenKind::RParen).is_some() {
                    return Ok(LogicTerm::Unit { span: token.span });
                }
                let inner = self.parse_logic_term()?;
                let close = self.expect(&TokenKind::RParen, "`)` in term")?;
                let mut inner = inner;
                if let LogicTerm::Unit { .. } = inner {
                    inner = LogicTerm::Unit {
                        span: token.span.join(close.span),
                    };
                }
                Ok(inner)
            }
            TokenKind::LBracket => {
                self.bump();
                let mut items = Vec::new();
                self.skip_newlines();
                if !self.check(&TokenKind::RBracket) {
                    loop {
                        items.push(self.parse_logic_term()?);
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_none() {
                            break;
                        }
                        self.skip_newlines();
                    }
                }
                let close = self.expect(&TokenKind::RBracket, "`]` in list")?;
                Ok(LogicTerm::List {
                    items,
                    span: token.span.join(close.span),
                })
            }
            TokenKind::Percent => {
                self.bump();
                self.expect(&TokenKind::LBrace, "`{` after `%`")?;
                self.skip_newlines();
                let mut fields = Vec::new();
                if !self.check(&TokenKind::RBrace) {
                    loop {
                        let name = self.expect_ident("record field name")?;
                        self.expect(&TokenKind::Colon, "`:` after field name")?;
                        self.skip_newlines();
                        let value = self.parse_logic_term()?;
                        fields.push((name, value));
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_none() {
                            break;
                        }
                        self.skip_newlines();
                    }
                }
                let close = self.expect(&TokenKind::RBrace, "`}` in record")?;
                Ok(LogicTerm::Record {
                    fields,
                    span: token.span.join(close.span),
                })
            }
            other => Err(Diagnostic::parse(
                format!("expected a logic term, found {}", other.describe()),
                token.span,
            )),
        }
    }

    fn parse_logic_goal(&mut self) -> Result<LogicGoal, ParseError> {
        self.parse_logic_or()
    }

    fn parse_logic_or(&mut self) -> Result<LogicGoal, ParseError> {
        let first = self.parse_logic_and()?;
        let mut goals = vec![first];
        loop {
            let saved = self.pos;
            self.skip_newlines();
            if self.eat(&TokenKind::Or).is_none() {
                self.pos = saved;
                break;
            }
            self.skip_newlines();
            goals.push(self.parse_logic_and()?);
        }
        if goals.len() == 1 {
            Ok(goals.remove(0))
        } else {
            let span = goals
                .first()
                .unwrap()
                .span()
                .join(goals.last().unwrap().span());
            Ok(LogicGoal::Or { goals, span })
        }
    }

    fn parse_logic_and(&mut self) -> Result<LogicGoal, ParseError> {
        let first = self.parse_logic_unary()?;
        let mut goals = vec![first];
        loop {
            let saved = self.pos;
            self.skip_newlines();
            if self.eat(&TokenKind::And).is_none() {
                self.pos = saved;
                break;
            }
            self.skip_newlines();
            goals.push(self.parse_logic_unary()?);
        }
        if goals.len() == 1 {
            Ok(goals.remove(0))
        } else {
            let span = goals
                .first()
                .unwrap()
                .span()
                .join(goals.last().unwrap().span());
            Ok(LogicGoal::And { goals, span })
        }
    }

    fn parse_logic_unary(&mut self) -> Result<LogicGoal, ParseError> {
        self.skip_newlines();
        let token = self.tokens[self.pos].clone();
        match token.kind {
            TokenKind::Not => {
                self.bump();
                let goal = self.parse_logic_unary()?;
                let span = token.span.join(goal.span());
                Ok(LogicGoal::Not {
                    goal: Box::new(goal),
                    span,
                })
            }
            TokenKind::Bang => {
                self.bump();
                Ok(LogicGoal::Cut { span: token.span })
            }
            TokenKind::LParen => {
                self.bump();
                let goal = self.parse_logic_or()?;
                self.expect(&TokenKind::RParen, "`)` in logic goal")?;
                Ok(goal)
            }
            TokenKind::Ident(name) => {
                self.bump();
                let ident = Ident::new(name, token.span);
                if self.eat(&TokenKind::Is).is_some() {
                    let target = LogicTerm::Var {
                        name: ident.name,
                        query: false,
                        span: ident.span,
                    };
                    self.skip_newlines();
                    let expr = self.parse_logic_arith()?;
                    let span = token.span.join(expr.span());
                    return Ok(LogicGoal::Is {
                        target,
                        expr: Box::new(expr),
                        span,
                    });
                }
                if self.eat(&TokenKind::LParen).is_some() {
                    self.skip_newlines();
                    let mut args = Vec::new();
                    if !self.check(&TokenKind::RParen) {
                        loop {
                            args.push(self.parse_logic_term()?);
                            self.skip_newlines();
                            if self.eat(&TokenKind::Comma).is_none() {
                                break;
                            }
                            self.skip_newlines();
                        }
                    }
                    let close = self.expect(&TokenKind::RParen, "`)` after relation arguments")?;
                    return Ok(LogicGoal::Atom {
                        name: ident.name,
                        args,
                        span: token.span.join(close.span),
                    });
                }
                Ok(LogicGoal::Atom {
                    name: ident.name,
                    args: Vec::new(),
                    span: token.span,
                })
            }
            other => Err(Diagnostic::parse(
                format!("expected a logic goal, found {}", other.describe()),
                token.span,
            )),
        }
    }

    fn parse_logic_arith(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_logic_arith_mul()?;
        loop {
            if self.eat(&TokenKind::Plus).is_some() {
                self.skip_newlines();
                let right = self.parse_logic_arith_mul()?;
                let span = left.span().join(right.span());
                left = Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(left),
                    rhs: Box::new(right),
                    span,
                };
            } else if self.eat(&TokenKind::Minus).is_some() {
                self.skip_newlines();
                let right = self.parse_logic_arith_mul()?;
                let span = left.span().join(right.span());
                left = Expr::Binary {
                    op: BinOp::Sub,
                    lhs: Box::new(left),
                    rhs: Box::new(right),
                    span,
                };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_logic_arith_mul(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_logic_arith_unary()?;
        loop {
            let op = if self.eat(&TokenKind::Star).is_some() {
                BinOp::Mul
            } else if self.eat(&TokenKind::Slash).is_some() {
                BinOp::Div
            } else if self.eat(&TokenKind::Percent).is_some() {
                BinOp::Mod
            } else {
                break;
            };
            self.skip_newlines();
            let right = self.parse_logic_arith_unary()?;
            let span = left.span().join(right.span());
            left = Expr::Binary {
                op,
                lhs: Box::new(left),
                rhs: Box::new(right),
                span,
            };
        }
        Ok(left)
    }

    fn parse_logic_arith_unary(&mut self) -> Result<Expr, ParseError> {
        self.skip_newlines();
        let token = self.tokens[self.pos].clone();
        if self.eat(&TokenKind::Minus).is_some() {
            let expr = self.parse_logic_arith_unary()?;
            let span = token.span.join(expr.span());
            return Ok(Expr::Unary {
                op: UnOp::Neg,
                expr: Box::new(expr),
                span,
            });
        }
        match token.kind {
            TokenKind::Int(value) => {
                self.bump();
                Ok(Expr::Int {
                    value,
                    suffix: None,
                    span: token.span,
                })
            }
            TokenKind::Float(value) => {
                self.bump();
                Ok(Expr::Float {
                    value,
                    suffix: None,
                    span: token.span,
                })
            }
            TokenKind::Ident(name) => {
                self.bump();
                Ok(Expr::Ident(Ident::new(name, token.span)))
            }
            TokenKind::LParen => {
                self.bump();
                let expr = self.parse_logic_arith()?;
                self.expect(&TokenKind::RParen, "`)` in arithmetic expression")?;
                Ok(expr)
            }
            other => Err(Diagnostic::parse(
                format!(
                    "expected an arithmetic expression, found {}",
                    other.describe()
                ),
                token.span,
            )),
        }
    }

    fn parse_params(&mut self) -> Result<Vec<Param>, ParseError> {
        self.expect(&TokenKind::LParen, "`(` after name")?;
        self.skip_newlines();

        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                let param_name = self.expect_ident("parameter name")?;
                self.expect(&TokenKind::Colon, "`:` after parameter name")?;
                self.skip_newlines();
                let ty = self.parse_type()?;
                let span = param_name.span.join(ty.span());
                params.push(Param {
                    name: param_name,
                    ty,
                    span,
                });

                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
                self.skip_newlines();
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "`)` after parameters")?;
        Ok(params)
    }

    fn parse_type_params_only(&mut self) -> Result<Vec<TypeParam>, ParseError> {
        let mut type_params = Vec::new();
        self.skip_newlines();
        if self.eat(&TokenKind::LBracket).is_none() {
            return Ok(type_params);
        }
        self.skip_newlines();
        if !self.check(&TokenKind::RBracket) {
            loop {
                let param_name = self.expect_ident("type parameter")?;
                let mut bounds = Vec::new();
                if self.eat(&TokenKind::Colon).is_some() {
                    loop {
                        self.skip_newlines();
                        bounds.push(self.expect_ident("trait in type bound")?);
                        self.skip_newlines();
                        if self.eat(&TokenKind::Plus).is_none() {
                            break;
                        }
                    }
                }
                let span = param_name.span.join(
                    bounds
                        .last()
                        .map(|bound| bound.span)
                        .unwrap_or(param_name.span),
                );
                type_params.push(TypeParam {
                    name: param_name,
                    bounds,
                    span,
                });
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
                self.skip_newlines();
                if self.check(&TokenKind::RBracket) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RBracket, "`]` after type parameters")?;
        Ok(type_params)
    }

    fn parse_fn(
        &mut self,
        start: usize,
        is_pub: bool,
        is_async: bool,
        attributes: Vec<Attribute>,
    ) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Fn, "`fn`")?;
        let name = self.expect_ident("function name")?;

        let mut lifetimes = Vec::new();
        let mut type_params = Vec::new();
        self.skip_newlines();
        if self.eat(&TokenKind::LBracket).is_some() {
            self.skip_newlines();
            if !self.check(&TokenKind::RBracket) {
                loop {
                    if let TokenKind::Lifetime(name) = self.peek().clone() {
                        self.bump();
                        lifetimes.push(name);
                    } else {
                        let param_name = self.expect_ident("type parameter")?;
                        let mut bounds = Vec::new();
                        if self.eat(&TokenKind::Colon).is_some() {
                            loop {
                                self.skip_newlines();
                                bounds.push(self.expect_ident("trait in type bound")?);
                                self.skip_newlines();
                                if self.eat(&TokenKind::Plus).is_none() {
                                    break;
                                }
                            }
                        }
                        let span = param_name.span.join(
                            bounds
                                .last()
                                .map(|bound| bound.span)
                                .unwrap_or(param_name.span),
                        );
                        type_params.push(TypeParam {
                            name: param_name,
                            bounds,
                            span,
                        });
                    }

                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                    self.skip_newlines();
                    if self.check(&TokenKind::RBracket) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RBracket, "`]` after type parameters")?;
        }

        self.skip_newlines();
        let params = self.parse_params()?;
        self.skip_newlines();

        let ret = if self.eat(&TokenKind::Arrow).is_some() {
            self.skip_newlines();
            Some(self.parse_type()?)
        } else {
            None
        };

        self.skip_newlines();
        let body = self.parse_block()?;
        let span = Span::new(start, body.span.end);

        Ok(Item::Fn(FnDecl {
            attributes,
            is_pub,
            is_async,
            name,
            lifetimes,
            type_params,
            params,
            ret,
            body,
            span,
        }))
    }

    fn parse_type_decl(
        &mut self,
        start: usize,
        is_pub: bool,
        is_linear: bool,
        attributes: Vec<Attribute>,
    ) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Type, "`type`")?;
        let name = self.expect_ident("type name")?;

        let mut params = Vec::new();
        self.skip_newlines();
        if self.eat(&TokenKind::LBracket).is_some() {
            self.skip_newlines();
            if !self.check(&TokenKind::RBracket) {
                loop {
                    params.push(self.expect_ident("type parameter")?);
                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                    self.skip_newlines();
                    if self.check(&TokenKind::RBracket) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RBracket, "`]` after type parameters")?;
        }

        self.skip_newlines();
        self.expect(&TokenKind::Assign, "`=` in type declaration")?;
        self.skip_newlines();
        let value = self.parse_type()?;
        let span = Span::new(start, value.span().end);

        Ok(Item::Type(TypeDecl {
            attributes,
            is_pub,
            is_linear,
            name,
            params,
            value,
            span,
        }))
    }

    fn parse_trait(&mut self, start: usize, is_pub: bool) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Trait, "`trait`")?;
        let name = self.expect_ident("trait name")?;

        let mut params = Vec::new();
        self.skip_newlines();
        if self.eat(&TokenKind::LBracket).is_some() {
            self.skip_newlines();
            if !self.check(&TokenKind::RBracket) {
                loop {
                    params.push(self.expect_ident("trait parameter")?);
                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                    self.skip_newlines();
                    if self.check(&TokenKind::RBracket) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RBracket, "`]` after trait parameters")?;
        }

        self.skip_newlines();
        self.expect(&TokenKind::LBrace, "`{` in trait declaration")?;

        let mut methods = Vec::new();
        loop {
            self.skip_separators();
            if self.check(&TokenKind::RBrace) {
                break;
            }
            if self.check(&TokenKind::Eof) {
                return Err(self.error("unterminated trait: expected `}`"));
            }

            let method_start = self.peek_span().start;
            self.expect(&TokenKind::Fn, "`fn` in trait method")?;
            let method_name = self.expect_ident("trait method name")?;
            let method_params = self.parse_params()?;
            self.skip_newlines();
            let ret = if self.eat(&TokenKind::Arrow).is_some() {
                self.skip_newlines();
                Some(self.parse_type()?)
            } else {
                None
            };
            let saved = self.pos;
            self.skip_newlines();
            let body = if self.check(&TokenKind::LBrace) {
                Some(self.parse_block()?)
            } else {
                self.pos = saved;
                None
            };
            let end = body
                .as_ref()
                .map(|body| body.span.end)
                .or_else(|| ret.as_ref().map(|ty| ty.span().end))
                .or_else(|| method_params.last().map(|param| param.span.end))
                .unwrap_or(method_name.span.end);
            methods.push(TraitMethodDecl {
                name: method_name,
                params: method_params,
                ret,
                body,
                span: Span::new(method_start, end),
            });

            if !self.check(&TokenKind::RBrace)
                && !matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon)
            {
                return Err(self.error("expected a newline or `}` between methods"));
            }
        }

        let close = self.expect(&TokenKind::RBrace, "`}` at the end of the trait")?;
        Ok(Item::Trait(TraitDecl {
            is_pub,
            name,
            params,
            methods,
            span: Span::new(start, close.span.end),
        }))
    }

    fn parse_impl(&mut self, start: usize) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Impl, "`impl`")?;
        let type_params = self.parse_type_params_only()?;
        let trait_name = self.expect_ident("trait name in `impl`")?;

        self.expect(&TokenKind::LBracket, "`[` after trait name")?;
        self.skip_newlines();
        let mut trait_args = Vec::new();
        if !self.check(&TokenKind::RBracket) {
            loop {
                trait_args.push(self.parse_type()?);
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
                self.skip_newlines();
                if self.check(&TokenKind::RBracket) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RBracket, "`]` after trait arguments")?;

        self.skip_newlines();
        self.expect(&TokenKind::LBrace, "`{` in `impl`")?;

        let mut methods = Vec::new();
        loop {
            self.skip_separators();
            if self.check(&TokenKind::RBrace) {
                break;
            }
            if self.check(&TokenKind::Eof) {
                return Err(self.error("unterminated impl: expected `}`"));
            }

            let method_start = self.peek_span().start;
            let attributes = self.parse_attributes()?;
            match self.parse_fn(method_start, false, false, attributes)? {
                Item::Fn(function) => methods.push(function),
                _ => unreachable!("parse_fn returned a non-function"),
            }

            if !self.check(&TokenKind::RBrace)
                && !matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon)
            {
                return Err(self.error("expected a newline or `}` between methods"));
            }
        }

        let close = self.expect(&TokenKind::RBrace, "`}` at the end of the impl")?;
        Ok(Item::Impl(ImplDecl {
            type_params,
            trait_name,
            trait_args,
            methods,
            span: Span::new(start, close.span.end),
        }))
    }

    fn parse_mod(&mut self, start: usize, is_pub: bool) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Mod, "`mod`")?;
        let name = self.expect_ident("module name")?;
        self.skip_newlines();
        self.expect(&TokenKind::LBrace, "`{` after module name")?;

        let mut items = Vec::new();
        loop {
            self.skip_separators();
            if self.check(&TokenKind::RBrace) {
                break;
            }
            if self.check(&TokenKind::Eof) {
                return Err(self.error("unterminated module: expected `}`"));
            }

            items.push(self.parse_item()?);

            if !self.check(&TokenKind::RBrace)
                && !matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon)
            {
                return Err(self.error("expected a newline or `;` between module declarations"));
            }
        }

        let close = self.expect(&TokenKind::RBrace, "`}` at the end of the module")?;
        Ok(Item::Mod(ModDecl {
            is_pub,
            name,
            items,
            span: Span::new(start, close.span.end),
        }))
    }

    fn parse_use(&mut self, start: usize) -> Result<Item, ParseError> {
        self.expect(&TokenKind::Use, "`use`")?;
        let mut path = vec![self.expect_ident("import path")?];

        loop {
            if self.eat(&TokenKind::ColonColon).is_none() {
                break;
            }
            if self.eat(&TokenKind::Star).is_some() {
                let span = Span::new(start, self.peek_span().start);
                return Ok(Item::Use(UseDecl {
                    path,
                    glob: true,
                    alias: None,
                    span,
                }));
            }
            if self.eat(&TokenKind::LBrace).is_some() {
                let mut items = Vec::new();
                loop {
                    self.skip_newlines();
                    let name = self.expect_ident("name in grouped import")?;
                    let alias = if self.eat(&TokenKind::As).is_some() {
                        Some(self.expect_ident("import alias")?)
                    } else {
                        None
                    };
                    let mut item_path = path.clone();
                    item_path.push(name);
                    let span = Span::new(start, self.peek_span().start);
                    items.push(UseDecl {
                        path: item_path,
                        glob: false,
                        alias,
                        span,
                    });
                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                    self.skip_newlines();
                    if self.check(&TokenKind::RBrace) {
                        break;
                    }
                }
                self.expect(&TokenKind::RBrace, "`}` in grouped import")?;
                return Ok(Item::UseGroup(items));
            }
            path.push(self.expect_ident("import path segment")?);
        }

        let alias = if self.eat(&TokenKind::As).is_some() {
            Some(self.expect_ident("import alias")?)
        } else {
            None
        };
        let span = Span::new(start, self.peek_span().start);
        Ok(Item::Use(UseDecl {
            path,
            glob: false,
            alias,
            span,
        }))
    }

    // ------------------------------------------------------------------
    // Blocks and statements
    // ------------------------------------------------------------------

    fn parse_block(&mut self) -> Result<Block, ParseError> {
        let open = self.expect(&TokenKind::LBrace, "`{`")?;
        let mut stmts = Vec::new();

        loop {
            self.skip_separators();
            if self.check(&TokenKind::RBrace) {
                break;
            }
            if self.check(&TokenKind::Eof) {
                return Err(self.error("unterminated block: expected `}`"));
            }

            stmts.push(self.parse_stmt()?);

            if self.check(&TokenKind::Eof) {
                return Err(self.error("unterminated block: expected `}`"));
            }

            if !self.check(&TokenKind::RBrace)
                && !matches!(self.peek(), TokenKind::Newline | TokenKind::Semicolon)
            {
                return Err(self.error("expected a newline, `;` or `}`"));
            }
        }

        let close = self.expect(&TokenKind::RBrace, "`}` at the end of the block")?;
        Ok(Block {
            stmts,
            span: Span::new(open.span.start, close.span.end),
        })
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ParseError> {
        let start = self.peek_span().start;

        if self.eat(&TokenKind::While).is_some() {
            self.skip_newlines();
            let cond = self.parse_expr()?;
            self.skip_newlines();
            let body = self.parse_block()?;
            let span = Span::new(start, body.span.end);
            return Ok(Stmt::While { cond, body, span });
        }

        if self.eat(&TokenKind::For).is_some() {
            let name = self.expect_ident("loop variable")?;
            self.expect(&TokenKind::In, "`in` in `for`")?;
            self.skip_newlines();
            let iterable = self.parse_expr()?;
            self.skip_newlines();
            let body = self.parse_block()?;
            let span = Span::new(start, body.span.end);
            return Ok(Stmt::For {
                name,
                iterable,
                body,
                span,
            });
        }

        if self.eat(&TokenKind::Let).is_some() {
            let mutable = self.eat(&TokenKind::Mut).is_some();
            let name = self.expect_ident("name in `let`")?;
            let ty = if self.eat(&TokenKind::Colon).is_some() {
                self.skip_newlines();
                Some(self.parse_type()?)
            } else {
                None
            };
            self.expect(&TokenKind::Assign, "`=` after name in `let`")?;
            self.skip_newlines();
            let value = self.parse_expr()?;
            let span = Span::new(start, value.span().end);
            return Ok(Stmt::Let {
                mutable,
                name,
                ty,
                value,
                span,
            });
        }

        if self.eat(&TokenKind::Return).is_some() {
            let value = if matches!(
                self.peek(),
                TokenKind::Newline | TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof
            ) {
                None
            } else {
                Some(self.parse_expr()?)
            };
            let end = value
                .as_ref()
                .map(|expr| expr.span().end)
                .unwrap_or(self.peek_span().start);
            return Ok(Stmt::Return {
                value,
                span: Span::new(start, end),
            });
        }

        if self.eat(&TokenKind::Break).is_some() {
            return Ok(Stmt::Break {
                span: Span::new(start, self.peek_span().start),
            });
        }

        if self.eat(&TokenKind::Continue).is_some() {
            return Ok(Stmt::Continue {
                span: Span::new(start, self.peek_span().start),
            });
        }

        let expr = self.parse_expr()?;

        if self.eat(&TokenKind::Define).is_some() {
            self.skip_newlines();
            let value = self.parse_expr()?;
            let span = Span::new(start, value.span().end);
            return Ok(Stmt::Assign {
                target: expr,
                value,
                span,
            });
        }

        Ok(Stmt::Expr(expr))
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.skip_newlines();
        self.parse_pipeline()
    }

    fn parse_pipeline(&mut self) -> Result<Expr, ParseError> {
        let first = self.parse_or()?;

        // `|` may start a new line, as in the design doc.
        // If there is no pipeline, roll back so the newline remains
        // a statement separator.
        let save = self.pos;
        self.skip_newlines();
        if !self.check(&TokenKind::Pipe) {
            self.pos = save;
            return Ok(first);
        }

        let start = first.span().start;
        let mut stages = vec![first];
        loop {
            self.bump(); // `|`
            self.skip_newlines();
            stages.push(self.parse_or()?);

            let save = self.pos;
            self.skip_newlines();
            if !self.check(&TokenKind::Pipe) {
                self.pos = save;
                break;
            }
        }

        let end = stages.last().unwrap().span().end;
        Ok(Expr::Pipeline {
            stages,
            span: Span::new(start, end),
        })
    }

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_and()?;
        loop {
            let matched =
                self.eat(&TokenKind::Or).is_some() || self.eat(&TokenKind::PipePipe).is_some();
            if !matched {
                break;
            }
            self.skip_newlines();
            let rhs = self.parse_and()?;
            let span = lhs.span().join(rhs.span());
            lhs = Expr::Binary {
                op: BinOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_cmp()?;
        loop {
            let matched =
                self.eat(&TokenKind::And).is_some() || self.eat(&TokenKind::AmpAmp).is_some();
            if !matched {
                break;
            }
            self.skip_newlines();
            let rhs = self.parse_cmp()?;
            let span = lhs.span().join(rhs.span());
            lhs = Expr::Binary {
                op: BinOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::NotEq => BinOp::NotEq,
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::Le => BinOp::Le,
                TokenKind::Ge => BinOp::Ge,
                _ => break,
            };
            if self.peek_at_is(1, &TokenKind::RParen) {
                break;
            }
            self.bump();
            self.skip_newlines();
            let rhs = self.parse_add()?;
            let span = lhs.span().join(rhs.span());
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                TokenKind::Shl => BinOp::Shl,
                TokenKind::Shr => BinOp::Shr,
                _ => break,
            };
            if self.peek_at_is(1, &TokenKind::RParen) {
                break;
            }
            self.bump();
            self.skip_newlines();
            let rhs = self.parse_mul()?;
            let span = lhs.span().join(rhs.span());
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            if self.peek_at_is(1, &TokenKind::RParen) {
                break;
            }
            self.bump();
            self.skip_newlines();
            let rhs = self.parse_unary()?;
            let span = lhs.span().join(rhs.span());
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        let start = self.peek_span().start;

        if self.eat(&TokenKind::Amp).is_some() {
            let mutable = self.eat(&TokenKind::Mut).is_some();
            self.skip_newlines();
            let expr = self.parse_unary()?;
            let end = expr.span().end;
            return Ok(Expr::Ref {
                mutable,
                expr: Box::new(expr),
                span: Span::new(start, end),
            });
        }

        if self.eat(&TokenKind::Star).is_some() {
            self.skip_newlines();
            let expr = self.parse_unary()?;
            let end = expr.span().end;
            return Ok(Expr::Unary {
                op: UnOp::Deref,
                expr: Box::new(expr),
                span: Span::new(start, end),
            });
        }

        if self.eat(&TokenKind::Minus).is_some() {
            self.skip_newlines();
            let expr = self.parse_unary()?;
            let end = expr.span().end;
            return Ok(Expr::Unary {
                op: UnOp::Neg,
                expr: Box::new(expr),
                span: Span::new(start, end),
            });
        }

        if self.eat(&TokenKind::Not).is_some() {
            self.skip_newlines();
            let expr = self.parse_unary()?;
            let end = expr.span().end;
            return Ok(Expr::Unary {
                op: UnOp::Not,
                expr: Box::new(expr),
                span: Span::new(start, end),
            });
        }

        if self.eat(&TokenKind::Await).is_some() {
            self.skip_newlines();
            let expr = self.parse_unary()?;
            let end = expr.span().end;
            return Ok(Expr::Await {
                expr: Box::new(expr),
                span: Span::new(start, end),
            });
        }

        if self.eat(&TokenKind::Spawn).is_some() {
            self.skip_newlines();
            let block = self.parse_block()?;
            let end = block.span.end;
            return Ok(Expr::Spawn {
                block,
                span: Span::new(start, end),
            });
        }

        self.parse_application()
    }

    /// Tacit application: `where \odd`, `map \le_u32`.
    /// Explicit word arguments are separated by spaces and do not require parentheses.
    fn parse_application(&mut self) -> Result<Expr, ParseError> {
        let callee = self.parse_postfix()?;
        if !self.check(&TokenKind::Backslash) {
            return Ok(callee);
        }

        let mut args = Vec::new();
        while self.check(&TokenKind::Backslash) {
            args.push(self.parse_primary()?);
        }
        let span = callee.span().join(args.last().unwrap().span());
        Ok(Expr::Call {
            callee: Box::new(callee),
            args,
            span,
        })
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_primary()?;

        loop {
            if self.eat(&TokenKind::Question).is_some() {
                let span = expr
                    .span()
                    .join(self.tokens[self.pos.saturating_sub(1)].span);
                expr = Expr::Question {
                    expr: Box::new(expr),
                    span,
                };
                continue;
            }

            if self.eat(&TokenKind::Dot).is_some() {
                let field = self.expect_ident("field name after `.`")?;
                let span = expr.span().join(field.span);
                expr = Expr::Field {
                    base: Box::new(expr),
                    field,
                    span,
                };
                continue;
            }

            if self.check(&TokenKind::LParen) {
                let (args, close) = self.parse_call_args()?;
                let span = expr.span().join(close);
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                    span,
                };
                continue;
            }

            if self.check(&TokenKind::LBracket) {
                let open = self.bump();
                self.skip_newlines();
                let index = self.parse_expr()?;
                self.skip_newlines();
                let close = self.expect(&TokenKind::RBracket, "`]` after index")?;
                let span = Span::new(expr.span().start, close.span.end);
                let _ = open;
                expr = Expr::Index {
                    base: Box::new(expr),
                    index: Box::new(index),
                    span,
                };
                continue;
            }

            break;
        }

        Ok(expr)
    }

    fn parse_call_args(&mut self) -> Result<(Vec<Expr>, Span), ParseError> {
        self.expect(&TokenKind::LParen, "`(`")?;
        self.skip_newlines();

        let mut args = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                args.push(self.parse_argument()?);
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
                self.skip_newlines();
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }

        let close = self.expect(&TokenKind::RParen, "`)` after arguments")?;
        Ok((args, close.span))
    }

    /// A call argument may be a section: `map (2 *)`, `fold(0, + 1)`.
    fn parse_argument(&mut self) -> Result<Expr, ParseError> {
        self.skip_newlines();
        let start = self.peek_span().start;

        if let Some(op) = current_binop(self.peek()) {
            if !matches!(self.peek(), TokenKind::Amp | TokenKind::Star)
                && !self.peek_at_is(1, &TokenKind::RParen)
            {
                let is_prefix_minus = matches!(self.peek(), TokenKind::Minus)
                    && self.tokens[self.pos].span.end == self.tokens[self.pos + 1].span.start;
                if !is_prefix_minus {
                    self.bump();
                    self.skip_newlines();
                    let rhs = self.parse_expr()?;
                    let span = Span::new(start, rhs.span().end);
                    return Ok(Expr::SectionRight {
                        op,
                        rhs: Box::new(rhs),
                        span,
                    });
                }
            }
        }

        let expr = self.parse_expr()?;
        if let Some(op) = current_binop(self.peek()) {
            if self.peek_at_is(1, &TokenKind::RParen) {
                let op_token = self.bump();
                return Ok(Expr::SectionLeft {
                    op,
                    lhs: Box::new(expr),
                    span: Span::new(start, op_token.span.end),
                });
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        self.skip_newlines();
        let token = self.tokens[self.pos].clone();

        match token.kind {
            TokenKind::Int(value) => {
                self.bump();
                Ok(Expr::Int {
                    value,
                    suffix: None,
                    span: token.span,
                })
            }
            TokenKind::IntSuffixed(value, suffix) => {
                self.bump();
                Ok(Expr::Int {
                    value,
                    suffix: Some(suffix),
                    span: token.span,
                })
            }
            TokenKind::Float(value) => {
                self.bump();
                Ok(Expr::Float {
                    value,
                    suffix: None,
                    span: token.span,
                })
            }
            TokenKind::FloatSuffixed(value, suffix) => {
                self.bump();
                Ok(Expr::Float {
                    value,
                    suffix: Some(suffix),
                    span: token.span,
                })
            }
            TokenKind::Str(value) => {
                self.bump();
                Ok(Expr::Str {
                    value,
                    span: token.span,
                })
            }
            TokenKind::Char(value) => {
                self.bump();
                Ok(Expr::Char {
                    value,
                    span: token.span,
                })
            }
            TokenKind::Bytes(value) => {
                self.bump();
                Ok(Expr::Bytes {
                    value,
                    span: token.span,
                })
            }
            TokenKind::True | TokenKind::False => {
                let value = matches!(token.kind, TokenKind::True);
                self.bump();
                Ok(Expr::Bool {
                    value,
                    span: token.span,
                })
            }
            TokenKind::Solve | TokenKind::Query => {
                self.bump();
                let goal = self.parse_logic_goal()?;
                let span = token.span.join(goal.span());
                Ok(Expr::Solve { goal, span })
            }
            TokenKind::Ident(name) => {
                self.bump();
                let ident = Ident::new(name, token.span);

                if self.check(&TokenKind::Arrow) {
                    self.bump();
                    self.skip_newlines();
                    let body = self.parse_expr()?;
                    let span = Span::new(ident.span.start, body.span().end);
                    return Ok(Expr::Lambda {
                        params: vec![ident],
                        body: Box::new(body),
                        span,
                    });
                }

                let mut segments = vec![ident];
                while self.eat(&TokenKind::ColonColon).is_some() {
                    segments.push(self.expect_ident("path segment")?);
                }

                if segments.len() == 1 {
                    Ok(Expr::Ident(segments.remove(0)))
                } else {
                    let span = segments
                        .first()
                        .unwrap()
                        .span
                        .join(segments.last().unwrap().span);
                    Ok(Expr::Path { segments, span })
                }
            }
            TokenKind::Backslash => {
                self.bump();
                let name = self.expect_ident("word name after `\\`")?;
                let span = Span::new(token.span.start, name.span.end);
                Ok(Expr::Quote { name, span })
            }
            TokenKind::LParen => self.parse_paren(),
            TokenKind::LBracket => self.parse_list(),
            TokenKind::PercentLBrace => self.parse_record(),
            TokenKind::LBrace => {
                let block = self.parse_block()?;
                Ok(Expr::Block(block))
            }
            TokenKind::If => self.parse_if(),
            TokenKind::Match => self.parse_match(),
            other => Err(self.error(format!(
                "expected an expression, found {}",
                other.describe()
            ))),
        }
    }

    fn parse_paren(&mut self) -> Result<Expr, ParseError> {
        let start = self.peek_span().start;

        if self.lambda_ahead().is_some() {
            self.expect(&TokenKind::LParen, "`(`")?;
            self.skip_newlines();
            let mut params = Vec::new();
            if !self.check(&TokenKind::RParen) {
                loop {
                    params.push(self.expect_ident("lambda parameter")?);
                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                    self.skip_newlines();
                    if self.check(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RParen, "`)` after lambda parameters")?;
            self.expect(&TokenKind::Arrow, "`->` after lambda parameters")?;
            self.skip_newlines();
            let body = self.parse_expr()?;
            let span = Span::new(start, body.span().end);
            return Ok(Expr::Lambda {
                params,
                body: Box::new(body),
                span,
            });
        }

        self.expect(&TokenKind::LParen, "`(`")?;
        self.skip_newlines();

        if self.check(&TokenKind::RParen) {
            let close = self.bump();
            return Ok(Expr::Unit {
                span: Span::new(start, close.span.end),
            });
        }

        // Right section: `(* 2)`.
        if let Some(op) = current_binop(self.peek()) {
            if !matches!(self.peek(), TokenKind::Amp | TokenKind::Star)
                && !self.peek_at_is(1, &TokenKind::RParen)
            {
                let is_prefix_minus = matches!(self.peek(), TokenKind::Minus)
                    && self.tokens[self.pos].span.end == self.tokens[self.pos + 1].span.start;
                if !is_prefix_minus {
                    self.bump();
                    self.skip_newlines();
                    let rhs = self.parse_expr()?;
                    let close = self.expect(&TokenKind::RParen, "`)` after section")?;
                    return Ok(Expr::SectionRight {
                        op,
                        rhs: Box::new(rhs),
                        span: Span::new(start, close.span.end),
                    });
                }
            }
        }

        let first = self.parse_expr()?;
        self.skip_newlines();

        if self.eat(&TokenKind::Comma).is_some() {
            let mut items = vec![first];
            self.skip_newlines();
            if !self.check(&TokenKind::RParen) {
                loop {
                    items.push(self.parse_expr()?);
                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                    self.skip_newlines();
                    if self.check(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            let close = self.expect(&TokenKind::RParen, "`)` after tuple")?;
            return Ok(Expr::Tuple {
                items,
                span: Span::new(start, close.span.end),
            });
        }

        // Left section: `(2 *)`.
        if let Some(op) = current_binop(self.peek()) {
            if self.peek_at_is(1, &TokenKind::RParen) {
                self.bump();
                let close = self.expect(&TokenKind::RParen, "`)` after section")?;
                return Ok(Expr::SectionLeft {
                    op,
                    lhs: Box::new(first),
                    span: Span::new(start, close.span.end),
                });
            }
        }

        self.expect(&TokenKind::RParen, "`)`")?;
        Ok(first)
    }

    fn lambda_ahead(&self) -> Option<usize> {
        let mut index = self.pos;
        if !self.token_at_is(index, &TokenKind::LParen) {
            return None;
        }
        index += 1;
        while self.token_at_is(index, &TokenKind::Newline) {
            index += 1;
        }

        if self.token_at_is(index, &TokenKind::RParen) {
            index += 1;
            while self.token_at_is(index, &TokenKind::Newline) {
                index += 1;
            }
            return self.token_at_is(index, &TokenKind::Arrow).then_some(index);
        }

        loop {
            if !matches!(self.tokens.get(index), Some(token) if matches!(token.kind, TokenKind::Ident(_)))
            {
                return None;
            }
            index += 1;
            while self.token_at_is(index, &TokenKind::Newline) {
                index += 1;
            }

            if self.token_at_is(index, &TokenKind::Comma) {
                index += 1;
                while self.token_at_is(index, &TokenKind::Newline) {
                    index += 1;
                }
                if self.token_at_is(index, &TokenKind::RParen) {
                    break;
                }
                continue;
            }
            break;
        }

        if !self.token_at_is(index, &TokenKind::RParen) {
            return None;
        }
        index += 1;
        while self.token_at_is(index, &TokenKind::Newline) {
            index += 1;
        }
        self.token_at_is(index, &TokenKind::Arrow).then_some(index)
    }

    fn token_at_is(&self, index: usize, kind: &TokenKind) -> bool {
        self.tokens
            .get(index)
            .is_some_and(|token| token.kind.same_variant(kind))
    }

    fn parse_list(&mut self) -> Result<Expr, ParseError> {
        let open = self.expect(&TokenKind::LBracket, "`[`")?;
        self.skip_newlines();

        let mut items = Vec::new();
        if !self.check(&TokenKind::RBracket) {
            loop {
                items.push(self.parse_expr()?);
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
                self.skip_newlines();
                if self.check(&TokenKind::RBracket) {
                    break;
                }
            }
        }

        let close = self.expect(&TokenKind::RBracket, "`]` at the end of the list")?;
        Ok(Expr::List {
            items,
            span: Span::new(open.span.start, close.span.end),
        })
    }

    fn parse_record(&mut self) -> Result<Expr, ParseError> {
        let open = self.expect(&TokenKind::PercentLBrace, "`%{`")?;
        self.skip_newlines();

        let mut fields = Vec::new();
        if !self.check(&TokenKind::RBrace) {
            loop {
                let name = self.expect_ident("record field name")?;
                let value = if self.eat(&TokenKind::Colon).is_some() {
                    self.skip_newlines();
                    self.parse_expr()?
                } else {
                    Expr::Ident(name.clone())
                };
                fields.push((name, value));
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
                self.skip_newlines();
                if self.check(&TokenKind::RBrace) {
                    break;
                }
            }
        }

        let close = self.expect(&TokenKind::RBrace, "`}` at the end of the record")?;
        Ok(Expr::Record {
            fields,
            span: Span::new(open.span.start, close.span.end),
        })
    }

    fn parse_if(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(&TokenKind::If, "`if`")?.span.start;
        self.skip_newlines();
        let cond = self.parse_expr()?;
        self.skip_newlines();
        let then_block = self.parse_block()?;

        let else_branch = if self.eat(&TokenKind::Else).is_some() {
            self.skip_newlines();
            if self.check(&TokenKind::If) {
                Some(Box::new(self.parse_if()?))
            } else {
                Some(Box::new(Expr::Block(self.parse_block()?)))
            }
        } else {
            None
        };

        let end = else_branch
            .as_ref()
            .map(|expr| expr.span().end)
            .unwrap_or(then_block.span.end);
        Ok(Expr::If {
            cond: Box::new(cond),
            then_block,
            else_branch,
            span: Span::new(start, end),
        })
    }

    fn parse_match(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(&TokenKind::Match, "`match`")?.span.start;
        self.skip_newlines();
        let scrutinee = self.parse_expr()?;
        self.skip_newlines();
        self.expect(&TokenKind::LBrace, "`{` after `match`")?;

        let mut arms = Vec::new();
        loop {
            self.skip_separators();
            if self.check(&TokenKind::RBrace) {
                break;
            }

            let pattern = self.parse_pattern()?;
            self.skip_newlines();
            let guard = if self.eat(&TokenKind::If).is_some() {
                self.skip_newlines();
                Some(self.parse_expr()?)
            } else {
                None
            };

            self.skip_newlines();
            self.expect(&TokenKind::FatArrow, "`=>` in `match` arm")?;
            self.skip_newlines();
            let body = self.parse_expr()?;
            let span = pattern.span().join(body.span());
            arms.push(MatchArm {
                pattern,
                guard,
                body,
                span,
            });

            self.skip_newlines();
            let _ = self.eat(&TokenKind::Comma);
        }

        let close = self.expect(&TokenKind::RBrace, "`}` at the end of `match`")?;
        Ok(Expr::Match {
            scrutinee: Box::new(scrutinee),
            arms,
            span: Span::new(start, close.span.end),
        })
    }

    // ------------------------------------------------------------------
    // Patterns
    // ------------------------------------------------------------------

    fn parse_pattern(&mut self) -> Result<Pattern, ParseError> {
        let first = self.parse_pattern_atom()?;
        if !self.check(&TokenKind::Pipe) {
            return Ok(first);
        }

        let mut pattern = first;
        while self.eat(&TokenKind::Pipe).is_some() {
            self.skip_newlines();
            let right = self.parse_pattern_atom()?;
            let span = pattern.span().join(right.span());
            pattern = Pattern::Or {
                left: Box::new(pattern),
                right: Box::new(right),
                span,
            };
        }
        Ok(pattern)
    }

    fn parse_pattern_atom(&mut self) -> Result<Pattern, ParseError> {
        let token = self.tokens[self.pos].clone();

        match token.kind {
            TokenKind::Ident(name) => {
                self.bump();
                if name == "_" {
                    return Ok(Pattern::Wildcard { span: token.span });
                }

                let ident = Ident::new(name, token.span);
                let mut path = vec![ident];
                while self.eat(&TokenKind::ColonColon).is_some() {
                    path.push(self.expect_ident("constructor segment")?);
                }

                if self.eat(&TokenKind::LParen).is_some() {
                    self.skip_newlines();
                    let mut args = Vec::new();
                    if !self.check(&TokenKind::RParen) {
                        loop {
                            args.push(self.parse_pattern()?);
                            self.skip_newlines();
                            if self.eat(&TokenKind::Comma).is_none() {
                                break;
                            }
                            self.skip_newlines();
                            if self.check(&TokenKind::RParen) {
                                break;
                            }
                        }
                    }
                    let close =
                        self.expect(&TokenKind::RParen, "`)` after constructor arguments")?;
                    return Ok(Pattern::Constructor {
                        path,
                        args,
                        span: Span::new(token.span.start, close.span.end),
                    });
                }

                if path.len() == 1 {
                    Ok(Pattern::Ident(path.remove(0)))
                } else {
                    let span = path.first().unwrap().span.join(path.last().unwrap().span);
                    Ok(Pattern::Constructor {
                        path,
                        args: Vec::new(),
                        span,
                    })
                }
            }
            TokenKind::Int(value) | TokenKind::IntSuffixed(value, _) => {
                self.bump();
                Ok(Pattern::Literal {
                    value: Literal::Int(value),
                    span: token.span,
                })
            }
            TokenKind::True | TokenKind::False => {
                let value = matches!(token.kind, TokenKind::True);
                self.bump();
                Ok(Pattern::Literal {
                    value: Literal::Bool(value),
                    span: token.span,
                })
            }
            TokenKind::Str(value) => {
                self.bump();
                Ok(Pattern::Literal {
                    value: Literal::Str(value),
                    span: token.span,
                })
            }
            TokenKind::Char(value) => {
                self.bump();
                Ok(Pattern::Literal {
                    value: Literal::Char(value),
                    span: token.span,
                })
            }
            TokenKind::LBracket => self.parse_list_pattern(),
            TokenKind::PercentLBrace => self.parse_record_pattern(),
            TokenKind::LParen => self.parse_tuple_pattern(),
            other => Err(self.error(format!("expected a pattern, found {}", other.describe()))),
        }
    }

    fn parse_list_pattern(&mut self) -> Result<Pattern, ParseError> {
        let open = self.expect(&TokenKind::LBracket, "`[`")?;
        self.skip_newlines();

        let mut items = Vec::new();
        let mut rest = None;

        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RBracket) {
                break;
            }

            if self.eat(&TokenKind::DotDot).is_some() {
                self.skip_newlines();
                if self.is_ident() {
                    rest = Some(Box::new(Pattern::Ident(
                        self.expect_ident("rest pattern name")?,
                    )));
                } else {
                    rest = Some(Box::new(Pattern::Wildcard {
                        span: self.peek_span(),
                    }));
                }
                self.skip_newlines();
                break;
            }

            items.push(self.parse_pattern()?);
            self.skip_newlines();

            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
        }

        let close = self.expect(&TokenKind::RBracket, "`]` in list pattern")?;
        Ok(Pattern::List {
            items,
            rest,
            span: Span::new(open.span.start, close.span.end),
        })
    }

    fn parse_record_pattern(&mut self) -> Result<Pattern, ParseError> {
        let open = self.expect(&TokenKind::PercentLBrace, "`%{`")?;
        self.skip_newlines();

        let mut fields = Vec::new();
        if !self.check(&TokenKind::RBrace) {
            loop {
                let name = self.expect_ident("field name in pattern")?;
                let pattern = if self.eat(&TokenKind::Colon).is_some() {
                    self.skip_newlines();
                    Some(self.parse_pattern()?)
                } else {
                    None
                };
                fields.push((name, pattern));
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
                self.skip_newlines();
                if self.check(&TokenKind::RBrace) {
                    break;
                }
            }
        }

        let close = self.expect(&TokenKind::RBrace, "`}` in record pattern")?;
        Ok(Pattern::Record {
            fields,
            span: Span::new(open.span.start, close.span.end),
        })
    }

    fn parse_tuple_pattern(&mut self) -> Result<Pattern, ParseError> {
        let open = self.expect(&TokenKind::LParen, "`(`")?;
        self.skip_newlines();

        let mut items = Vec::new();
        let mut trailing_comma = false;

        if !self.check(&TokenKind::RParen) {
            loop {
                items.push(self.parse_pattern()?);
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_some() {
                    trailing_comma = true;
                    self.skip_newlines();
                    if self.check(&TokenKind::RParen) {
                        break;
                    }
                } else {
                    trailing_comma = false;
                    break;
                }
            }
        }

        let close = self.expect(&TokenKind::RParen, "`)` in pattern")?;

        if items.len() == 1 && !trailing_comma {
            Ok(items.remove(0))
        } else {
            Ok(Pattern::Tuple {
                items,
                span: Span::new(open.span.start, close.span.end),
            })
        }
    }

    // ------------------------------------------------------------------
    // Types
    // ------------------------------------------------------------------

    fn parse_type(&mut self) -> Result<TypeExpr, ParseError> {
        self.skip_newlines();
        let first = self.parse_type_ref()?;
        if !self.check(&TokenKind::Pipe) {
            return Ok(first);
        }

        let start = first.span().start;
        let mut variants = vec![first];
        while self.eat(&TokenKind::Pipe).is_some() {
            self.skip_newlines();
            variants.push(self.parse_type_ref()?);
        }
        let end = variants.last().unwrap().span().end;
        Ok(TypeExpr::Sum {
            variants,
            span: Span::new(start, end),
        })
    }

    fn parse_type_ref(&mut self) -> Result<TypeExpr, ParseError> {
        let start = self.peek_span().start;
        if self.eat(&TokenKind::Amp).is_some() {
            let lifetime = if let TokenKind::Lifetime(name) = self.peek().clone() {
                self.bump();
                Some(name)
            } else {
                None
            };
            let mutable = self.eat(&TokenKind::Mut).is_some();
            self.skip_newlines();
            let inner = self.parse_type_ref()?;
            let end = inner.span().end;
            return Ok(TypeExpr::Ref {
                mutable,
                lifetime,
                inner: Box::new(inner),
                span: Span::new(start, end),
            });
        }
        self.parse_type_primary()
    }

    fn parse_type_primary(&mut self) -> Result<TypeExpr, ParseError> {
        self.skip_newlines();
        let token = self.tokens[self.pos].clone();

        match token.kind {
            TokenKind::Fn => {
                self.bump();
                self.skip_newlines();
                self.expect(&TokenKind::LParen, "`(` after `fn` in function type")?;
                self.skip_newlines();
                let mut params = Vec::new();
                if !self.check(&TokenKind::RParen) {
                    loop {
                        params.push(self.parse_type()?);
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_none() {
                            break;
                        }
                        self.skip_newlines();
                    }
                }
                self.expect(&TokenKind::RParen, "`)` in function type")?;
                self.skip_newlines();
                self.expect(&TokenKind::Arrow, "`->` in function type")?;
                self.skip_newlines();
                let ret = self.parse_type()?;
                let span = Span::new(token.span.start, ret.span().end);
                Ok(TypeExpr::Function {
                    params,
                    ret: Box::new(ret),
                    span,
                })
            }
            TokenKind::LBracket => {
                self.bump();
                self.skip_newlines();
                let inner = self.parse_type()?;
                self.skip_newlines();
                let close = self.expect(&TokenKind::RBracket, "`]` in list type")?;
                Ok(TypeExpr::List {
                    inner: Box::new(inner),
                    span: Span::new(token.span.start, close.span.end),
                })
            }
            TokenKind::PercentLBrace => {
                self.bump();
                self.skip_newlines();
                let mut fields = Vec::new();
                let mut open = false;
                let mut tail = None;
                if !self.check(&TokenKind::RBrace) {
                    loop {
                        self.skip_newlines();
                        if self.check(&TokenKind::RBrace) {
                            break;
                        }
                        if self.eat(&TokenKind::DotDot).is_some() {
                            open = true;
                            self.skip_newlines();
                            if self.is_ident() {
                                tail = Some(self.expect_ident("row variable")?);
                            }
                            self.skip_newlines();
                            break;
                        }
                        let name = self.expect_ident("type field name")?;
                        self.expect(&TokenKind::Colon, "`:` after field name")?;
                        self.skip_newlines();
                        let ty = self.parse_type()?;
                        fields.push((name, ty));
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_none() {
                            break;
                        }
                        self.skip_newlines();
                        if self.check(&TokenKind::RBrace) {
                            break;
                        }
                    }
                }
                let close = self.expect(&TokenKind::RBrace, "`}` in record type")?;
                Ok(TypeExpr::Record {
                    fields,
                    open,
                    tail,
                    span: Span::new(token.span.start, close.span.end),
                })
            }
            TokenKind::LParen => {
                self.bump();
                self.skip_newlines();
                if self.check(&TokenKind::RParen) {
                    let close = self.bump();
                    return Ok(TypeExpr::Unit {
                        span: Span::new(token.span.start, close.span.end),
                    });
                }

                let mut items = vec![self.parse_type()?];
                self.skip_newlines();
                let mut tuple = false;
                while self.eat(&TokenKind::Comma).is_some() {
                    tuple = true;
                    self.skip_newlines();
                    if self.check(&TokenKind::RParen) {
                        break;
                    }
                    items.push(self.parse_type()?);
                    self.skip_newlines();
                }
                let close = self.expect(&TokenKind::RParen, "`)` in type")?;

                if items.len() == 1 && !tuple {
                    Ok(items.remove(0))
                } else {
                    Ok(TypeExpr::Tuple {
                        items,
                        span: Span::new(token.span.start, close.span.end),
                    })
                }
            }
            TokenKind::Ident(name) => {
                self.bump();
                let mut path = vec![Ident::new(name, token.span)];
                while self.eat(&TokenKind::ColonColon).is_some() {
                    path.push(self.expect_ident("type segment")?);
                }

                let mut args = Vec::new();
                if self.eat(&TokenKind::LBracket).is_some() {
                    self.skip_newlines();
                    if !self.check(&TokenKind::RBracket) {
                        loop {
                            args.push(self.parse_type()?);
                            self.skip_newlines();
                            if self.eat(&TokenKind::Comma).is_none() {
                                break;
                            }
                            self.skip_newlines();
                            if self.check(&TokenKind::RBracket) {
                                break;
                            }
                        }
                    }
                    self.expect(&TokenKind::RBracket, "`]` after type arguments")?;
                } else if self.eat(&TokenKind::LParen).is_some() {
                    // ADT variant: `Some(T)`.
                    self.skip_newlines();
                    if !self.check(&TokenKind::RParen) {
                        loop {
                            args.push(self.parse_type()?);
                            self.skip_newlines();
                            if self.eat(&TokenKind::Comma).is_none() {
                                break;
                            }
                            self.skip_newlines();
                            if self.check(&TokenKind::RParen) {
                                break;
                            }
                        }
                    }
                    self.expect(&TokenKind::RParen, "`)` after variant arguments")?;
                }

                let span = path.first().unwrap().span.join(path.last().unwrap().span);
                Ok(TypeExpr::Named { path, args, span })
            }
            other => Err(self.error(format!("expected a type, found {}", other.describe()))),
        }
    }
}

fn current_binop(kind: &TokenKind) -> Option<BinOp> {
    Some(match kind {
        TokenKind::Plus => BinOp::Add,
        TokenKind::Minus => BinOp::Sub,
        TokenKind::Star => BinOp::Mul,
        TokenKind::Slash => BinOp::Div,
        TokenKind::Percent => BinOp::Mod,
        TokenKind::EqEq => BinOp::Eq,
        TokenKind::NotEq => BinOp::NotEq,
        TokenKind::Lt => BinOp::Lt,
        TokenKind::Gt => BinOp::Gt,
        TokenKind::Le => BinOp::Le,
        TokenKind::Ge => BinOp::Ge,
        TokenKind::Amp => BinOp::BitAnd,
        TokenKind::Shl => BinOp::Shl,
        TokenKind::Shr => BinOp::Shr,
        TokenKind::And => BinOp::And,
        TokenKind::Or => BinOp::Or,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_src(src: &str) -> Program {
        parse_source(src).unwrap_or_else(|error| panic!("parse error: {error:?}\n{src}"))
    }

    #[test]
    fn parses_function_and_pipeline() {
        let program = parse_src(
            "fn main(args: [Str]) -> Result[(), Error] {\n\
             \x20 let xs = [1, 2, 3]\n\
             \x20 xs | map (2 *) | sum\n\
             }",
        );

        assert_eq!(program.items.len(), 1);
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        assert_eq!(function.name.name, "main");
        assert_eq!(function.params.len(), 1);
        assert!(function.ret.is_some());
        assert_eq!(function.body.stmts.len(), 2);

        let Stmt::Expr(Expr::Pipeline { stages, .. }) = &function.body.stmts[1] else {
            panic!("expected a pipeline");
        };
        assert_eq!(stages.len(), 3);
        assert!(matches!(&stages[1], Expr::Call { .. }));
        assert!(matches!(
            &stages[1],
            Expr::Call { args, .. } if matches!(&args[0], Expr::SectionLeft { op: BinOp::Mul, .. })
        ));
    }

    #[test]
    fn parses_pipeline_across_newlines() {
        let program = parse_src(
            "fn total(xs: [Int]) -> Int {\n\
             \x20 xs\n\
             \x20   | where \\odd\n\
             \x20   | map (2 *)\n\
             \x20   | sum\n\
             }",
        );
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        let Stmt::Expr(Expr::Pipeline { stages, .. }) = &function.body.stmts[0] else {
            panic!("expected a multiline pipeline");
        };
        assert_eq!(stages.len(), 4);
    }

    #[test]
    fn parses_lambdas_and_sections() {
        let program = parse_src(
            "fn f() {\n\
             \x20 xs | map (x -> x * 2) | where (2 *)\n\
             }",
        );
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        let Stmt::Expr(Expr::Pipeline { stages, .. }) = &function.body.stmts[0] else {
            panic!("expected a pipeline");
        };
        assert!(matches!(
            &stages[1],
            Expr::Call { args, .. } if matches!(&args[0], Expr::Lambda { .. })
        ));
        assert!(matches!(
            &stages[2],
            Expr::Call { args, .. } if matches!(&args[0], Expr::SectionLeft { op: BinOp::Mul, .. })
        ));
    }

    #[test]
    fn parses_borrows_and_deref() {
        parse_src(
            "fn main() {\n\
             \x20 let mut x: Int = 1\n\
             \x20 let shared = &x\n\
             \x20 {\n\
             \x20   let exclusive = &mut x\n\
             \x20   *exclusive := 2\n\
             \x20 }\n\
             \x20 println(*shared)\n\
             }",
        );
    }

    #[test]
    fn parses_traits_and_impls() {
        let program = parse_src(
            "trait Pretty[T] {\n\
             \x20 fn pretty(x: T) -> Str\n\
             }\n\
             impl Pretty[Int] {\n\
             \x20 fn pretty(x: Int) -> Str { \"x\" }\n\
             }",
        );
        assert_eq!(program.items.len(), 2);
        assert!(matches!(program.items[0], Item::Trait(_)));
        assert!(matches!(program.items[1], Item::Impl(_)));
    }

    #[test]
    fn parses_shifts() {
        let program = parse_src("fn main() { println(1 << 2 >> 1) }");
        let Item::Fn(main) = &program.items[0] else {
            panic!("expected main");
        };
        assert!(matches!(main.body.stmts[0], Stmt::Expr(Expr::Call { .. })));
    }

    #[test]
    fn parses_logic_relations_and_solve() {
        let program = parse_src(
            "rel parent(Str, Str)\n\
             fact parent(\"Alice\", \"Bob\")\n\
             rel ancestor(A: Str, B: Str) {\n\
             \x20 parent(A, B)\n\
             \x20 or (parent(A, M) and ancestor(M, B))\n\
             }\n\
             table ancestor/2\n\
             fn main() { solve ancestor(\"Alice\", ?who) | each (sol -> println(sol.who)) }",
        );
        assert!(matches!(program.items[0], Item::Rel(_)));
        assert!(matches!(program.items[1], Item::Fact(_)));
        assert!(matches!(program.items[3], Item::Table(_)));
        let Item::Fn(main) = &program.items[4] else {
            panic!("expected main");
        };
        assert!(matches!(
            main.body.stmts[0],
            Stmt::Expr(Expr::Pipeline { .. })
        ));
    }

    #[test]
    fn parses_query_as_solve_alias() {
        let program = parse_src(
            "rel parent(Str, Str)\n\
             fact parent(\"Alice\", \"Bob\")\n\
             fn main() { query parent(\"Alice\", ?who) | each (sol -> println(sol.who)) }",
        );
        let function = match &program.items[2] {
            Item::Fn(function) => function,
            _ => panic!("expected a function"),
        };
        let Stmt::Expr(Expr::Pipeline { stages, .. }) = &function.body.stmts[0] else {
            panic!("expected a pipeline");
        };
        assert!(matches!(stages[0], Expr::Solve { .. }));
    }

    #[test]
    fn parses_generic_impl_and_default_method() {
        let program = parse_src(
            "trait Describe[T] {\n\
             \x20 fn describe(x: T) -> Str\n\
             \x20 fn greet(x: T) -> Str { \"hi \" + describe(x) }\n\
             }\n\
             impl[T: Describe] Describe[[T]] {\n\
             \x20 fn describe(xs: [T]) -> Str { \"list\" }\n\
             }",
        );
        let Item::Trait(decl) = &program.items[0] else {
            panic!("expected a trait");
        };
        assert!(decl.methods[1].body.is_some());
        let Item::Impl(decl) = &program.items[1] else {
            panic!("expected an impl");
        };
        assert_eq!(decl.type_params.len(), 1);
        assert_eq!(decl.type_params[0].bounds[0].name, "Describe");
    }

    #[test]
    fn parses_open_record_types() {
        let program = parse_src("fn name_of[R](r: %{name: Str, ..R}) -> Str { r.name }");
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        let TypeExpr::Record { open, tail, .. } = &function.params[0].ty else {
            panic!("expected a record");
        };
        assert!(*open);
        assert_eq!(tail.as_ref().unwrap().name, "R");
    }

    #[test]
    fn parses_explicit_lifetimes() {
        let program = parse_src("fn identity['a](x: &'a Int) -> &'a Int { x }");
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        assert_eq!(function.lifetimes, vec!["a".to_string()]);
        let TypeExpr::Ref { lifetime, .. } = &function.params[0].ty else {
            panic!("expected a reference");
        };
        assert_eq!(lifetime.as_deref(), Some("a"));
    }

    #[test]
    fn parses_generic_functions() {
        let program = parse_src("fn max_of[T: Ord, U](a: T, b: U) -> T { a }");
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        assert_eq!(function.type_params.len(), 2);
        assert_eq!(function.type_params[0].name.name, "T");
        assert_eq!(function.type_params[0].bounds[0].name, "Ord");
        assert!(function.type_params[1].bounds.is_empty());
    }

    #[test]
    fn parses_loops() {
        let program = parse_src(
            "fn main() {\n\
             \x20 for x in [1, 2] {\n\
             \x20   println(x)\n\
             \x20 }\n\
             \x20 while true {\n\
             \x20   break\n\
             \x20 }\n\
             }",
        );
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        assert!(matches!(function.body.stmts[0], Stmt::For { .. }));
        assert!(matches!(function.body.stmts[1], Stmt::While { .. }));
    }

    #[test]
    fn parses_match() {
        let program = parse_src(
            "fn classify(n: Int) -> Str {\n\
             \x20 match n {\n\
             \x20   0 => \"zero\"\n\
             \x20   x if x < 0 => \"negative\"\n\
             \x20   _ => \"positive\"\n\
             \x20 }\n\
             }",
        );
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        let Stmt::Expr(Expr::Match { arms, .. }) = &function.body.stmts[0] else {
            panic!("expected a match");
        };
        assert_eq!(arms.len(), 3);
        assert!(arms[1].guard.is_some());
        assert!(matches!(arms[2].pattern, Pattern::Wildcard { .. }));
    }

    #[test]
    fn parses_adts_and_records() {
        let program = parse_src(
            "type Option[T] = None | Some(T)\n\
             type Header = %{ magic: u32, version: u16 }\n\
             linear type Transaction = %{ id: u64 }",
        );
        assert_eq!(program.items.len(), 3);

        let Item::Type(option) = &program.items[0] else {
            panic!("expected a type");
        };
        assert_eq!(option.params.len(), 1);
        assert!(matches!(option.value, TypeExpr::Sum { .. }));

        let Item::Type(header) = &program.items[1] else {
            panic!("expected a type");
        };
        assert!(matches!(header.value, TypeExpr::Record { .. }));

        let Item::Type(transaction) = &program.items[2] else {
            panic!("expected a type");
        };
        assert!(transaction.is_linear);
    }

    #[test]
    fn parses_records_and_lists() {
        let program = parse_src(
            "fn main() {\n\
             \x20 let xs = [1, 2, 3]\n\
             \x20 let h = %{ name: \"x\", age: 3 }\n\
             \x20 xs[0]\n\
             }",
        );
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected a function");
        };
        assert_eq!(function.body.stmts.len(), 3);
        assert!(matches!(
            &function.body.stmts[0],
            Stmt::Let { value: Expr::List { items, .. }, .. } if items.len() == 3
        ));
        assert!(matches!(
            &function.body.stmts[1],
            Stmt::Let { value: Expr::Record { fields, .. }, .. } if fields.len() == 2
        ));
        assert!(matches!(
            &function.body.stmts[2],
            Stmt::Expr(Expr::Index { .. })
        ));
    }

    #[test]
    fn parses_type_attributes() {
        let program = parse_source("@send type Job = %{ id: Int }").expect("parse");
        let Item::Type(decl) = &program.items[0] else {
            panic!("expected type");
        };
        assert_eq!(decl.attributes.len(), 1);
        assert_eq!(decl.attributes[0].name.name, "send");
    }

    #[test]
    fn parses_function_types() {
        let program =
            parse_source("fn apply(f: fn(Int) -> Int, x: Int) -> Int { f(x) }").expect("parse");
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected function");
        };
        assert!(matches!(function.params[0].ty, TypeExpr::Function { .. }));
    }

    #[test]
    fn parses_function_attributes() {
        let program = parse_source("@send @sync fn f(x: Int) -> Int { x }").expect("parse");
        let Item::Fn(function) = &program.items[0] else {
            panic!("expected function");
        };
        assert_eq!(function.attributes.len(), 2);
        assert_eq!(function.attributes[0].name.name, "send");
        assert_eq!(function.attributes[1].name.name, "sync");
    }

    #[test]
    fn parses_modules_and_uses() {
        let program = parse_src(
            "mod elf {\n\
             \x20 pub fn header() -> Header { %{ magic: 0 } }\n\
             }\n\
             use elf::header\n\
             use elf::*",
        );
        assert_eq!(program.items.len(), 3);
        assert!(matches!(program.items[0], Item::Mod(_)));
        assert!(matches!(&program.items[1], Item::Use(use_decl) if !use_decl.glob));
        assert!(matches!(&program.items[2], Item::Use(use_decl) if use_decl.glob));
    }

    #[test]
    fn rejects_unclosed_block() {
        let error = parse_source("fn main() { let x = 1").unwrap_err();
        assert!(error.message.contains("unterminated block"));
    }

    /// Deterministic xorshift, so a failure is reproducible from the seed alone.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn pick(&mut self, choices: &[char]) -> char {
            choices[(self.next() % choices.len() as u64) as usize]
        }
    }

    const FUZZ_ALPHABET: &[char] = &[
        'a', 'Z', '_', '0', '9', ' ', '\n', '\t', '"', '\\', '{', '}', '(', ')', '[', ']', ',',
        ':', ';', '.', '+', '-', '*', '/', '%', '<', '>', '=', '!', '&', '|', '^', '~', '?', '@',
        '#', '$', 'é', '日', '٣', '\u{0}', '\u{7f}', '😀',
    ];

    #[test]
    fn never_panics_on_arbitrary_input() {
        // The parser sees whatever survived the lexer, including half-written
        // files and nonsense. A panic here takes the whole `skn` process down.
        let mut rng = Rng(0x0f1e_2d3c_4b5a_6978);
        for _ in 0..300 {
            let length = (rng.next() % 40) as usize;
            let source: String = (0..length).map(|_| rng.pick(FUZZ_ALPHABET)).collect();
            let first = parse_source(&source);
            let second = parse_source(&source);
            assert_eq!(
                first.as_ref().err().map(|error| error.message.clone()),
                second.as_ref().err().map(|error| error.message.clone()),
                "parsing is not deterministic for {source:?}"
            );
            // A diagnostic always names the stage that produced it: the parser
            // reports `Parse`, and a lexer failure that reaches here keeps `Lex`.
            if let Err(error) = &first {
                assert!(
                    matches!(
                        error.code,
                        pl_diagnostics::ErrorCode::Parse | pl_diagnostics::ErrorCode::Lex
                    ),
                    "{error:?} for {source:?}"
                );
            }
        }
    }

    #[test]
    fn never_panics_on_truncated_examples() {
        // An editor asks for diagnostics on every prefix of a file.
        let example = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/pipeline.kn"
        ))
        .expect("read examples/pipeline.kn");
        assert!(example.len() > 100, "example is suspiciously small");
        for end in 0..=example.len() {
            if !example.is_char_boundary(end) {
                continue;
            }
            let _ = parse_source(&example[..end]);
        }
    }
}

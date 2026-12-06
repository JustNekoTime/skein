//! Лексер PL: токены, spans и диагностические ошибки.
//!
//! Лексер не знает о грамматике. Его задача — выдать поток токенов
//! с байтовыми диапазонами, включая значимые переводы строк.

use std::fmt;

/// Байтовый диапазон в исходнике: `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub const fn empty(at: usize) -> Self {
        Self { start: at, end: at }
    }

    pub fn join(self, other: Span) -> Span {
        Span::new(self.start.min(other.start), self.end.max(other.end))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntSuffix {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntSuffix {
    pub fn as_str(self) -> &'static str {
        match self {
            IntSuffix::I8 => "i8",
            IntSuffix::I16 => "i16",
            IntSuffix::I32 => "i32",
            IntSuffix::I64 => "i64",
            IntSuffix::U8 => "u8",
            IntSuffix::U16 => "u16",
            IntSuffix::U32 => "u32",
            IntSuffix::U64 => "u64",
        }
    }

    pub fn is_signed(self) -> bool {
        matches!(
            self,
            IntSuffix::I8 | IntSuffix::I16 | IntSuffix::I32 | IntSuffix::I64
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatSuffix {
    F64,
}

impl FloatSuffix {
    pub fn as_str(self) -> &'static str {
        match self {
            FloatSuffix::F64 => "f64",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Lifetime(String),
    Int(i64),
    IntSuffixed(i64, IntSuffix),
    Float(f64),
    FloatSuffixed(f64, FloatSuffix),
    Str(String),
    Char(char),
    Bytes(Vec<u8>),

    // Ключевые слова
    Fn,
    Let,
    Mut,
    If,
    Else,
    Match,
    While,
    For,
    In,
    Return,
    Break,
    Continue,
    Type,
    Linear,
    Trait,
    Impl,
    Rel,
    Fact,
    Table,
    Solve,
    Query,
    Mod,
    Use,
    Pub,
    As,
    Async,
    Await,
    Spawn,
    True,
    False,
    And,
    Or,
    Not,
    Is,

    // Пунктуация
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    ColonColon,
    Semicolon,
    Dot,
    DotDot,
    DotDotEq,
    Arrow,
    FatArrow,
    Assign,
    Define,
    Question,
    Bang,
    Backslash,
    Pipe,
    Amp,
    AmpAmp,
    At,
    PipePipe,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PercentLBrace,
    EqEq,
    NotEq,
    Lt,
    Gt,
    Le,
    Ge,
    Shl,
    Shr,

    Newline,
    Eof,
}

impl TokenKind {
    /// Сравнивает только вариант, игнорируя payload.
    /// Нужно парсеру для проверок пунктуации.
    pub fn same_variant(&self, other: &TokenKind) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    pub fn describe(&self) -> String {
        match self {
            TokenKind::Ident(_) => "идентификатор".into(),
            TokenKind::Lifetime(_) => "лайфтайм".into(),
            TokenKind::Int(_) | TokenKind::IntSuffixed(_, _) => "целое число".into(),
            TokenKind::Float(_) | TokenKind::FloatSuffixed(_, _) => "вещественное число".into(),
            TokenKind::Str(_) => "строка".into(),
            TokenKind::Char(_) => "символ".into(),
            TokenKind::Bytes(_) => "байтовая строка".into(),

            TokenKind::Fn => "`fn`".into(),
            TokenKind::Let => "`let`".into(),
            TokenKind::Mut => "`mut`".into(),
            TokenKind::If => "`if`".into(),
            TokenKind::Else => "`else`".into(),
            TokenKind::Match => "`match`".into(),
            TokenKind::While => "`while`".into(),
            TokenKind::For => "`for`".into(),
            TokenKind::In => "`in`".into(),
            TokenKind::Return => "`return`".into(),
            TokenKind::Break => "`break`".into(),
            TokenKind::Continue => "`continue`".into(),
            TokenKind::Type => "`type`".into(),
            TokenKind::Linear => "`linear`".into(),
            TokenKind::Trait => "`trait`".into(),
            TokenKind::Impl => "`impl`".into(),
            TokenKind::Rel => "`rel`".into(),
            TokenKind::Fact => "`fact`".into(),
            TokenKind::Table => "`table`".into(),
            TokenKind::Solve => "`solve`".into(),
            TokenKind::Query => "`query`".into(),
            TokenKind::Mod => "`mod`".into(),
            TokenKind::Use => "`use`".into(),
            TokenKind::Pub => "`pub`".into(),
            TokenKind::As => "`as`".into(),
            TokenKind::Async => "`async`".into(),
            TokenKind::Await => "`await`".into(),
            TokenKind::Spawn => "`spawn`".into(),
            TokenKind::True => "`true`".into(),
            TokenKind::False => "`false`".into(),
            TokenKind::And => "`and`".into(),
            TokenKind::Or => "`or`".into(),
            TokenKind::Not => "`not`".into(),
            TokenKind::Is => "`is`".into(),

            TokenKind::LParen => "`(`".into(),
            TokenKind::RParen => "`)`".into(),
            TokenKind::LBrace => "`{`".into(),
            TokenKind::RBrace => "`}`".into(),
            TokenKind::LBracket => "`[`".into(),
            TokenKind::RBracket => "`]`".into(),
            TokenKind::Comma => "`,`".into(),
            TokenKind::Colon => "`:`".into(),
            TokenKind::ColonColon => "`::`".into(),
            TokenKind::Semicolon => "`;`".into(),
            TokenKind::Dot => "`.`".into(),
            TokenKind::DotDot => "`..`".into(),
            TokenKind::DotDotEq => "`..=`".into(),
            TokenKind::Arrow => "`->`".into(),
            TokenKind::FatArrow => "`=>`".into(),
            TokenKind::Assign => "`=`".into(),
            TokenKind::Define => "`:=`".into(),
            TokenKind::Question => "`?`".into(),
            TokenKind::Bang => "`!`".into(),
            TokenKind::Backslash => "`\\`".into(),
            TokenKind::Pipe => "`|`".into(),
            TokenKind::Amp => "`&`".into(),
            TokenKind::AmpAmp => "`&&`".into(),
            TokenKind::At => "`@`".into(),
            TokenKind::PipePipe => "`||`".into(),
            TokenKind::Plus => "`+`".into(),
            TokenKind::Minus => "`-`".into(),
            TokenKind::Star => "`*`".into(),
            TokenKind::Slash => "`/`".into(),
            TokenKind::Percent => "`%`".into(),
            TokenKind::PercentLBrace => "`%{`".into(),
            TokenKind::EqEq => "`==`".into(),
            TokenKind::NotEq => "`!=`".into(),
            TokenKind::Lt => "`<`".into(),
            TokenKind::Gt => "`>`".into(),
            TokenKind::Le => "`<=`".into(),
            TokenKind::Ge => "`>=`".into(),
            TokenKind::Shl => "`<<`".into(),
            TokenKind::Shr => "`>>`".into(),
            TokenKind::Newline => "перевод строки".into(),
            TokenKind::Eof => "конец файла".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub message: String,
    pub span: Span,
    pub code: &'static str,
}

impl LexError {
    fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
            code: "PL0001",
        }
    }
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for LexError {}

/// Токенизирует исходник.
pub fn tokenize(src: &str) -> Result<Vec<Token>, LexError> {
    Lexer::new(src).tokenize()
}

pub struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        loop {
            let token = self.next_token()?;
            let eof = matches!(token.kind, TokenKind::Eof);
            tokens.push(token);
            if eof {
                return Ok(tokens);
            }
        }
    }

    fn next_token(&mut self) -> Result<Token, LexError> {
        loop {
            while matches!(self.peek(), Some(' ' | '\t' | '\r')) {
                self.bump();
            }

            match self.peek() {
                Some('\n') => {
                    let start = self.pos;
                    self.bump();
                    return Ok(Token::new(TokenKind::Newline, Span::new(start, self.pos)));
                }
                Some('#') => {
                    if self.starts_with("#-") {
                        let saw_newline = self.skip_block_comment()?;
                        if saw_newline {
                            let end = self.pos;
                            return Ok(Token::new(
                                TokenKind::Newline,
                                Span::new(end.saturating_sub(1), end),
                            ));
                        }
                        continue;
                    }
                    self.skip_line_comment();
                    continue;
                }
                _ => break,
            }
        }

        let start = self.pos;
        let c = match self.peek() {
            Some(c) => c,
            None => {
                return Ok(Token::new(TokenKind::Eof, Span::new(self.pos, self.pos)));
            }
        };

        let kind = match c {
            '0'..='9' => self.lex_number()?,
            '"' => {
                self.bump();
                TokenKind::Str(self.lex_string(start)?)
            }
            '\'' => {
                if let Some(name) = self.try_lifetime() {
                    TokenKind::Lifetime(name)
                } else {
                    self.bump();
                    TokenKind::Char(self.lex_char(start)?)
                }
            }
            'b' if self.starts_with("b\"") => {
                self.bump();
                self.bump();
                TokenKind::Bytes(self.lex_bytes(start)?)
            }
            c if is_ident_start(c) => {
                let ident = self.lex_ident();
                keyword(&ident).unwrap_or(TokenKind::Ident(ident))
            }
            _ => self.lex_operator(start)?,
        };

        Ok(Token::new(kind, Span::new(start, self.pos)))
    }

    fn lex_operator(&mut self, start: usize) -> Result<TokenKind, LexError> {
        if let Some(kind) = self.multi_operator() {
            return Ok(kind);
        }

        let kind = match self.bump() {
            Some('(') => TokenKind::LParen,
            Some(')') => TokenKind::RParen,
            Some('{') => TokenKind::LBrace,
            Some('}') => TokenKind::RBrace,
            Some('[') => TokenKind::LBracket,
            Some(']') => TokenKind::RBracket,
            Some(',') => TokenKind::Comma,
            Some(':') => TokenKind::Colon,
            Some(';') => TokenKind::Semicolon,
            Some('.') => TokenKind::Dot,
            Some('=') => TokenKind::Assign,
            Some('?') => TokenKind::Question,
            Some('!') => TokenKind::Bang,
            Some('\\') => TokenKind::Backslash,
            Some('|') => TokenKind::Pipe,
            Some('&') => TokenKind::Amp,
            Some('@') => TokenKind::At,
            Some('+') => TokenKind::Plus,
            Some('-') => TokenKind::Minus,
            Some('*') => TokenKind::Star,
            Some('/') => TokenKind::Slash,
            Some('%') => TokenKind::Percent,
            Some('<') => TokenKind::Lt,
            Some('>') => TokenKind::Gt,
            Some(other) => {
                return Err(LexError::new(
                    format!("неизвестный символ `{other}`"),
                    Span::new(start, self.pos),
                ));
            }
            None => {
                return Err(LexError::new(
                    "неожиданный конец файла",
                    Span::new(start, self.pos),
                ));
            }
        };
        Ok(kind)
    }

    /// Потребляет многосимвольный оператор, если он есть.
    /// Порядок проверок важен: `..=` раньше `..`, `%{` раньше `%` и т.д.
    fn multi_operator(&mut self) -> Option<TokenKind> {
        let (text, kind) = if self.starts_with("..=") {
            ("..=", TokenKind::DotDotEq)
        } else if self.starts_with("%{") {
            ("%{", TokenKind::PercentLBrace)
        } else if self.starts_with("::") {
            ("::", TokenKind::ColonColon)
        } else if self.starts_with("->") {
            ("->", TokenKind::Arrow)
        } else if self.starts_with("=>") {
            ("=>", TokenKind::FatArrow)
        } else if self.starts_with(":=") {
            (":=", TokenKind::Define)
        } else if self.starts_with("==") {
            ("==", TokenKind::EqEq)
        } else if self.starts_with("!=") {
            ("!=", TokenKind::NotEq)
        } else if self.starts_with("<=") {
            ("<=", TokenKind::Le)
        } else if self.starts_with(">=") {
            (">=", TokenKind::Ge)
        } else if self.starts_with("..") {
            ("..", TokenKind::DotDot)
        } else if self.starts_with("&&") {
            ("&&", TokenKind::AmpAmp)
        } else if self.starts_with("||") {
            ("||", TokenKind::PipePipe)
        } else if self.starts_with("<<") {
            ("<<", TokenKind::Shl)
        } else if self.starts_with(">>") {
            (">>", TokenKind::Shr)
        } else {
            return None;
        };

        for _ in 0..text.len() {
            self.bump();
        }
        Some(kind)
    }

    fn lex_ident(&mut self) -> String {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if is_ident_continue(c)) {
            self.bump();
        }
        self.src[start..self.pos].to_string()
    }

    fn lex_number(&mut self) -> Result<TokenKind, LexError> {
        let start = self.pos;

        if self.starts_with("0x") || self.starts_with("0X") {
            self.bump();
            self.bump();
            let mut digits = String::new();
            while matches!(self.peek(), Some(c) if c.is_ascii_hexdigit() || c == '_') {
                let c = self.bump().unwrap();
                if c != '_' {
                    digits.push(c);
                }
            }
            if digits.is_empty() {
                return Err(LexError::new(
                    "ожидалась хотя бы одна шестнадцатеричная цифра после `0x`",
                    Span::new(start, self.pos),
                ));
            }
            let value = i64::from_str_radix(&digits, 16).map_err(|_| {
                LexError::new(
                    "шестнадцатеричный литерал не помещается в i64",
                    Span::new(start, self.pos),
                )
            })?;
            let suffix = self.int_suffix();
            return Ok(match suffix {
                Some(suffix) => TokenKind::IntSuffixed(value, suffix),
                None => TokenKind::Int(value),
            });
        }

        if self.starts_with("0b") || self.starts_with("0B") {
            self.bump();
            self.bump();
            let mut digits = String::new();
            while matches!(self.peek(), Some('0' | '1' | '_')) {
                let c = self.bump().unwrap();
                if c != '_' {
                    digits.push(c);
                }
            }
            if digits.is_empty() {
                return Err(LexError::new(
                    "ожидалась хотя бы одна двоичная цифра после `0b`",
                    Span::new(start, self.pos),
                ));
            }
            let value = i64::from_str_radix(&digits, 2).map_err(|_| {
                LexError::new(
                    "двоичный литерал не помещается в i64",
                    Span::new(start, self.pos),
                )
            })?;
            let suffix = self.int_suffix();
            return Ok(match suffix {
                Some(suffix) => TokenKind::IntSuffixed(value, suffix),
                None => TokenKind::Int(value),
            });
        }

        let mut text = String::new();
        while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == '_') {
            let c = self.bump().unwrap();
            if c != '_' {
                text.push(c);
            }
        }

        let mut is_float = false;

        // `1.5` — float; `1..2` — integer и диапазон.
        if self.peek() == Some('.') && self.peek_next().is_some_and(|c| c.is_ascii_digit()) {
            is_float = true;
            self.bump();
            text.push('.');
            while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == '_') {
                let c = self.bump().unwrap();
                if c != '_' {
                    text.push(c);
                }
            }
        }

        // Экспонента: `1e9`, `1.5e-3`.
        if matches!(self.peek(), Some('e' | 'E')) {
            let exponent_ok = {
                let mut chars = self.src[self.pos..].chars();
                chars.next(); // e/E
                match chars.next() {
                    Some(c) if c.is_ascii_digit() => true,
                    Some('+' | '-') => chars.next().is_some_and(|c| c.is_ascii_digit()),
                    _ => false,
                }
            };
            if exponent_ok {
                is_float = true;
                text.push(self.bump().unwrap());
                if matches!(self.peek(), Some('+' | '-')) {
                    text.push(self.bump().unwrap());
                }
                while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == '_') {
                    let c = self.bump().unwrap();
                    if c != '_' {
                        text.push(c);
                    }
                }
            }
        }

        if is_float {
            let value = text.parse::<f64>().map_err(|_| {
                LexError::new(
                    "некорректный вещественный литерал",
                    Span::new(start, self.pos),
                )
            })?;
            let suffix = self.float_suffix();
            Ok(match suffix {
                Some(suffix) => TokenKind::FloatSuffixed(value, suffix),
                None => TokenKind::Float(value),
            })
        } else {
            let value = text.parse::<i64>().map_err(|_| {
                LexError::new(
                    "целочисленный литерал не помещается в i64",
                    Span::new(start, self.pos),
                )
            })?;
            let suffix = self.int_suffix();
            Ok(match suffix {
                Some(suffix) => TokenKind::IntSuffixed(value, suffix),
                None => TokenKind::Int(value),
            })
        }
    }

    fn int_suffix(&mut self) -> Option<IntSuffix> {
        const SUFFIXES: &[(IntSuffix, &str)] = &[
            (IntSuffix::I8, "i8"),
            (IntSuffix::I16, "i16"),
            (IntSuffix::I32, "i32"),
            (IntSuffix::I64, "i64"),
            (IntSuffix::U8, "u8"),
            (IntSuffix::U16, "u16"),
            (IntSuffix::U32, "u32"),
            (IntSuffix::U64, "u64"),
        ];

        for (suffix, text) in SUFFIXES {
            if self.starts_with(text) && self.suffix_boundary(text.len()) {
                for _ in 0..text.len() {
                    self.bump();
                }
                return Some(*suffix);
            }
        }
        None
    }

    fn float_suffix(&mut self) -> Option<FloatSuffix> {
        let text = "f64";
        if self.starts_with(text) && self.suffix_boundary(text.len()) {
            for _ in 0..text.len() {
                self.bump();
            }
            return Some(FloatSuffix::F64);
        }
        None
    }

    fn suffix_boundary(&self, len: usize) -> bool {
        let end = self.pos + len;
        if end > self.src.len() {
            return false;
        }
        !matches!(
            self.src[end..].chars().next(),
            Some(ch) if ch.is_ascii_alphanumeric() || ch == '_'
        )
    }

    fn try_lifetime(&mut self) -> Option<String> {
        let start = self.pos;
        let mut chars = self.src[start..].chars();
        if chars.next() != Some('\'') {
            return None;
        }

        let mut name = String::new();
        match chars.next() {
            Some(ch) if ch.is_ascii_alphabetic() || ch == '_' => name.push(ch),
            _ => return None,
        }

        loop {
            match chars.next() {
                Some(ch) if ch.is_ascii_alphanumeric() || ch == '_' => name.push(ch),
                Some('\'') => return None,
                _ => break,
            }
        }

        self.bump(); // `'`
        for _ in 0..name.chars().count() {
            self.bump();
        }
        Some(name)
    }

    fn lex_string(&mut self, start: usize) -> Result<String, LexError> {
        let mut out = String::new();
        loop {
            match self.bump() {
                Some('"') => return Ok(out),
                Some('\n') | None => {
                    return Err(LexError::new(
                        "незавершённый строковый литерал",
                        Span::new(start, self.pos),
                    ));
                }
                Some('\\') => out.push(self.lex_escape_char(start)?),
                Some(c) => out.push(c),
            }
        }
    }

    fn lex_bytes(&mut self, start: usize) -> Result<Vec<u8>, LexError> {
        let mut out = Vec::new();
        loop {
            match self.bump() {
                Some('"') => return Ok(out),
                Some('\n') | None => {
                    return Err(LexError::new(
                        "незавершённый байтовый литерал",
                        Span::new(start, self.pos),
                    ));
                }
                Some('\\') => out.extend(self.lex_escape_bytes(start)?),
                Some(c) => {
                    let mut buf = [0u8; 4];
                    out.extend(c.encode_utf8(&mut buf).as_bytes());
                }
            }
        }
    }

    fn lex_char(&mut self, start: usize) -> Result<char, LexError> {
        let c = match self.bump() {
            Some('\\') => self.lex_escape_char(start)?,
            Some('\n') | None => {
                return Err(LexError::new(
                    "незавершённый символьный литерал",
                    Span::new(start, self.pos),
                ));
            }
            Some(c) => c,
        };

        match self.bump() {
            Some('\'') => Ok(c),
            _ => Err(LexError::new(
                "ожидался закрывающий `'`",
                Span::new(start, self.pos),
            )),
        }
    }

    fn lex_escape_char(&mut self, start: usize) -> Result<char, LexError> {
        let c = match self.bump() {
            Some(c) => c,
            None => {
                return Err(LexError::new(
                    "незавершённая escape-последовательность",
                    Span::new(start, self.pos),
                ));
            }
        };

        Ok(match c {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '0' => '\0',
            '\\' => '\\',
            '"' => '"',
            '\'' => '\'',
            'x' => {
                let value = self.read_hex_digits(2, start)?;
                char::from_u32(value).ok_or_else(|| {
                    LexError::new("некорректный `\\x` escape", Span::new(start, self.pos))
                })?
            }
            'u' => {
                self.expect_char('{', start)?;
                let value = self.read_hex_until('}', start)?;
                char::from_u32(value).ok_or_else(|| {
                    LexError::new("некорректный Unicode escape", Span::new(start, self.pos))
                })?
            }
            other => {
                return Err(LexError::new(
                    format!("неизвестная escape-последовательность `\\{other}`"),
                    Span::new(start, self.pos),
                ));
            }
        })
    }

    fn lex_escape_bytes(&mut self, start: usize) -> Result<Vec<u8>, LexError> {
        let c = match self.bump() {
            Some(c) => c,
            None => {
                return Err(LexError::new(
                    "незавершённая escape-последовательность",
                    Span::new(start, self.pos),
                ));
            }
        };

        Ok(match c {
            'n' => vec![b'\n'],
            'r' => vec![b'\r'],
            't' => vec![b'\t'],
            '0' => vec![0],
            '\\' => vec![b'\\'],
            '"' => vec![b'"'],
            '\'' => vec![b'\''],
            'x' => {
                let value = self.read_hex_digits(2, start)?;
                vec![value as u8]
            }
            'u' => {
                self.expect_char('{', start)?;
                let value = self.read_hex_until('}', start)?;
                let ch = char::from_u32(value).ok_or_else(|| {
                    LexError::new("некорректный Unicode escape", Span::new(start, self.pos))
                })?;
                let mut buf = [0u8; 4];
                ch.encode_utf8(&mut buf).as_bytes().to_vec()
            }
            other => {
                return Err(LexError::new(
                    format!("неизвестная escape-последовательность `\\{other}`"),
                    Span::new(start, self.pos),
                ));
            }
        })
    }

    fn read_hex_digits(&mut self, count: usize, start: usize) -> Result<u32, LexError> {
        let mut value = 0u32;
        for _ in 0..count {
            let c = self
                .bump()
                .ok_or_else(|| LexError::new("ожидалась hex-цифра", Span::new(start, self.pos)))?;
            let digit = c.to_digit(16).ok_or_else(|| {
                LexError::new(
                    format!("ожидалась hex-цифра, получено `{c}`"),
                    Span::new(start, self.pos),
                )
            })?;
            value = value * 16 + digit;
        }
        Ok(value)
    }

    fn read_hex_until(&mut self, terminator: char, start: usize) -> Result<u32, LexError> {
        let mut value = 0u32;
        let mut any = false;
        loop {
            match self.bump() {
                Some(c) if c == terminator => {
                    if !any {
                        return Err(LexError::new(
                            "пустой Unicode escape",
                            Span::new(start, self.pos),
                        ));
                    }
                    return Ok(value);
                }
                Some(c) => {
                    let digit = c.to_digit(16).ok_or_else(|| {
                        LexError::new(
                            format!("ожидалась hex-цифра, получено `{c}`"),
                            Span::new(start, self.pos),
                        )
                    })?;
                    value = value.saturating_mul(16).saturating_add(digit);
                    any = true;
                }
                None => {
                    return Err(LexError::new(
                        "незавершённый Unicode escape",
                        Span::new(start, self.pos),
                    ));
                }
            }
        }
    }

    fn expect_char(&mut self, expected: char, start: usize) -> Result<(), LexError> {
        match self.bump() {
            Some(c) if c == expected => Ok(()),
            _ => Err(LexError::new(
                format!("ожидался `{expected}`"),
                Span::new(start, self.pos),
            )),
        }
    }

    fn skip_block_comment(&mut self) -> Result<bool, LexError> {
        let start = self.pos;
        self.pos += 2; // "#-"
        let mut depth = 1usize;
        let mut saw_newline = false;

        while self.pos < self.src.len() {
            if self.starts_with("#-") {
                depth += 1;
                self.pos += 2;
            } else if self.starts_with("-#") {
                depth -= 1;
                self.pos += 2;
                if depth == 0 {
                    return Ok(saw_newline);
                }
            } else {
                let c = self.bump().unwrap();
                if c == '\n' {
                    saw_newline = true;
                }
            }
        }

        Err(LexError::new(
            "незавершённый блочный комментарий",
            Span::new(start, self.pos),
        ))
    }

    fn skip_line_comment(&mut self) {
        while let Some(c) = self.peek() {
            if c == '\n' {
                break;
            }
            self.bump();
        }
    }

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_next(&self) -> Option<char> {
        let mut chars = self.src[self.pos..].chars();
        chars.next();
        chars.next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn starts_with(&self, text: &str) -> bool {
        self.src[self.pos..].starts_with(text)
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn keyword(text: &str) -> Option<TokenKind> {
    Some(match text {
        "fn" => TokenKind::Fn,
        "let" => TokenKind::Let,
        "mut" => TokenKind::Mut,
        "if" => TokenKind::If,
        "else" => TokenKind::Else,
        "match" => TokenKind::Match,
        "while" => TokenKind::While,
        "for" => TokenKind::For,
        "in" => TokenKind::In,
        "return" => TokenKind::Return,
        "break" => TokenKind::Break,
        "continue" => TokenKind::Continue,
        "type" => TokenKind::Type,
        "linear" => TokenKind::Linear,
        "trait" => TokenKind::Trait,
        "impl" => TokenKind::Impl,
        "rel" => TokenKind::Rel,
        "fact" => TokenKind::Fact,
        "table" => TokenKind::Table,
        "solve" => TokenKind::Solve,
        "query" => TokenKind::Query,
        "mod" => TokenKind::Mod,
        "use" => TokenKind::Use,
        "pub" => TokenKind::Pub,
        "as" => TokenKind::As,
        "async" => TokenKind::Async,
        "await" => TokenKind::Await,
        "spawn" => TokenKind::Spawn,
        "true" => TokenKind::True,
        "false" => TokenKind::False,
        "and" => TokenKind::And,
        "or" => TokenKind::Or,
        "not" => TokenKind::Not,
        "is" => TokenKind::Is,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        tokenize(src)
            .unwrap()
            .into_iter()
            .map(|token| token.kind)
            .collect()
    }

    #[test]
    fn keywords_and_idents() {
        assert_eq!(
            kinds("fn main"),
            vec![
                TokenKind::Fn,
                TokenKind::Ident("main".into()),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn pipeline() {
        assert_eq!(
            kinds("xs | map (2 *)"),
            vec![
                TokenKind::Ident("xs".into()),
                TokenKind::Pipe,
                TokenKind::Ident("map".into()),
                TokenKind::LParen,
                TokenKind::Int(2),
                TokenKind::Star,
                TokenKind::RParen,
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn comments_and_newlines() {
        assert_eq!(
            kinds("a # comment\nb"),
            vec![
                TokenKind::Ident("a".into()),
                TokenKind::Newline,
                TokenKind::Ident("b".into()),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn nested_block_comment() {
        assert_eq!(
            kinds("a #- one #- two -# three -# b"),
            vec![
                TokenKind::Ident("a".into()),
                TokenKind::Ident("b".into()),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn numbers() {
        assert_eq!(
            kinds("0xFF 0b1010 1_000 1.5 1e9 1..2"),
            vec![
                TokenKind::Int(255),
                TokenKind::Int(10),
                TokenKind::Int(1000),
                TokenKind::Float(1.5),
                TokenKind::Float(1e9),
                TokenKind::Int(1),
                TokenKind::DotDot,
                TokenKind::Int(2),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn numeric_suffixes() {
        assert_eq!(
            kinds("42u8 0xFFu16 1.5f64"),
            vec![
                TokenKind::IntSuffixed(42, IntSuffix::U8),
                TokenKind::IntSuffixed(255, IntSuffix::U16),
                TokenKind::FloatSuffixed(1.5, FloatSuffix::F64),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn lifetimes_and_chars() {
        assert_eq!(
            kinds("'a 'a' 'static"),
            vec![
                TokenKind::Lifetime("a".into()),
                TokenKind::Char('a'),
                TokenKind::Lifetime("static".into()),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn strings_and_bytes() {
        assert_eq!(
            kinds(r#""a\nb" b"\x7fELF" 'ж'"#),
            vec![
                TokenKind::Str("a\nb".into()),
                TokenKind::Bytes(vec![0x7f, b'E', b'L', b'F']),
                TokenKind::Char('ж'),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn operators() {
        assert_eq!(
            kinds("x := y -> z => 1 :: 2 ..= 3 %{a: 1}"),
            vec![
                TokenKind::Ident("x".into()),
                TokenKind::Define,
                TokenKind::Ident("y".into()),
                TokenKind::Arrow,
                TokenKind::Ident("z".into()),
                TokenKind::FatArrow,
                TokenKind::Int(1),
                TokenKind::ColonColon,
                TokenKind::Int(2),
                TokenKind::DotDotEq,
                TokenKind::Int(3),
                TokenKind::PercentLBrace,
                TokenKind::Ident("a".into()),
                TokenKind::Colon,
                TokenKind::Int(1),
                TokenKind::RBrace,
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn spans_cover_source() {
        let src = "fn main";
        let tokens = tokenize(src).unwrap();
        assert_eq!(&src[tokens[0].span.start..tokens[0].span.end], "fn");
        assert_eq!(&src[tokens[1].span.start..tokens[1].span.end], "main");
    }

    #[test]
    fn unterminated_string_is_an_error() {
        let error = tokenize("\"oops").unwrap_err();
        assert!(error.message.contains("незавершённый"));
    }
}

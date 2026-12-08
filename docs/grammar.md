# Skein grammar

This grammar describes the current parser (`crates/pl-parser`). It expands
the sketch in `docs/design.md` §4.9 and is a guide, not a formal
specification: when they disagree, the parser and the golden tests are the
source of truth.

- Golden AST: `crates/pl-parser/tests/golden/grammar.kn`,
  `crates/pl-parser/tests/golden/grammar.ast`.
- The golden test also parses every `examples/*.kn`.

## Lexical structure

- Comments: `# ...` to the end of the line.
- Identifiers: ASCII/Unicode letters, digits, `_`; they cannot start with a
  digit. Letters come from `char::is_alphabetic`, so combining marks (a
  decomposed `é`) are not part of an identifier — that would need an
  `XID_Continue` table.
- Int: decimal, with `_` separators; Float: `1.5`, `1e3`; Bool:
  `true`/`false`.
- Str: `"..."` with escape sequences and `{name}` / `{name:spec}`
  interpolation; `{{`/`}}` are literal braces.
- Char: `'a'`, `'\n'`, `'\u{1F600}'`.
- Bytes: `b"..."` with escape sequences.
- Attributes: `@send`, `@sync` (the lexer supports them; semantics are
  handled by the type checker).
- Keywords: `fn`, `async`, `spawn`, `await`, `let`, `mut`, `if`, `else`,
  `while`, `for`, `in`, `match`, `return`, `break`, `continue`, `type`,
  `linear`, `trait`, `impl`, `mod`, `use`, `pub`, `rel`, `fact`, `table`,
  `solve`, `query`, `not`, `is`, `and`, `or`, `cut`, `true`, `false`.

## Program

```ebnf
program     = item*
item        = attribute* (fn_decl | type_decl | trait_decl | impl_decl
            | rel_decl | fact_decl | table_decl | mod_decl | use_decl)
attribute   = "@" ident

mod_decl    = "mod" ident "{" item* "}"
use_decl    = "use" path ("::" "*")?
path        = ident ("::" ident)*

fn_decl     = "pub"? "async"? "fn" ident type_params? "(" params? ")"
              ("->" type)? block
type_params = "[" type_param ("," type_param)* "]"
type_param  = ident (":" ident ("+" ident)*)?
params      = param ("," param)*
param       = ident ":" type
block       = "{" stmt* "}"

type_decl   = "linear"? "type" ident type_params? "=" type
trait_decl  = "trait" ident type_params? "{" trait_method* "}"
trait_method= "fn" ident "(" params? ")" ("->" type)?
impl_decl   = "impl" ident "[" type_args "]" "{" fn_decl* "}"
```

`type_decl` accepts a sum of variants, a record, or an alias:

```ebnf
type        = ident ("[" type_args "]")?
            | "&" lifetime? "mut"? type
            | "[" type "]" | "%{" record_fields? "}"
            | "(" type ("," type)* ")"
            | type "|" type
record_fields = record_field ("," record_field)* ("," ".." ident?)?
record_field  = ident ":" type
lifetime    = "'" ident
type_args   = type ("," type)*
```

## Operators

Precedence from low to high:

```text
|            pipeline
or
and
not
== != < <= > >=
+ -
* / %
<< >>
& (bitwise and)
^ (bitwise xor)
| (bitwise or)
unary: - not await * & &mut spawn
postfix: ? .field (args) [index]
```

The pipeline `xs | map f | where p` is a left-associative chain of stages.
Sections `\name`, `\expr`, `expr \`, and `\expr` are used in pipelines.

## Expressions

```ebnf
expr        = pipeline
pipeline    = infix ("|" stage)*
stage       = infix | "\\" ident | "\\" expr
infix       = unary (binop unary)*
unary       = ("-" | "not" | "await" | "*") unary
            | "&" "mut"? unary
            | "spawn" block
            | postfix
postfix     = primary ("?" | "." ident | "(" args? ")" | "[" expr "]")*
primary     = literal | ident | "\\" ident | "(" expr ")"
            | "[" list "]" | "%{" record "}" | "{" block "}"
            | "match" expr "{" match_arms "}"
            | "if" expr block ("else" (block | if_expr))?
            | "solve" goal | "query" goal
            | "|>" pipeline

list        = (expr ("," expr)*)? ("," ".." expr?)?
record      = (ident ":" expr ("," ident ":" expr)*)?
match_arms  = match_arm (","? match_arm)*
match_arm   = pattern ("if" expr)? "=>" expr
```

Literals: Int, Float, Bool, Str, Char, Bytes, `()`.
`expr?` is the `Option`/`Result` propagation operator.
`await expr` is allowed only for `Task[T]`.
`spawn { ... }` creates a task; `async fn` returns `Task[T]`.

## Patterns

```ebnf
pattern     = "_" | ident | literal
            | "(" pattern ("," pattern)* ")"
            | "[" list_pattern "]"
            | "%{" record_pattern? "}"
            | path "(" pattern ("," pattern)* ")"
list_pattern = (pattern ("," pattern)*)? ("," ".." pattern?)?
record_pattern = (ident (":" pattern)? ("," ident (":" pattern)?)*)?
```

`..rest` in lists binds the remainder; `%{ name }` is shorthand for a field.
Literal patterns: Int/Float/Bool/Str/Char.

## Statements

```ebnf
stmt        = let_stmt | assign_stmt | expr_stmt
            | if_stmt | while_stmt | for_stmt
            | return_stmt | break_stmt | continue_stmt
let_stmt    = "let" "mut"? ident (":" type)? "=" expr
assign_stmt = lvalue ":=" expr
lvalue      = ident | lvalue "." ident | lvalue "[" expr "]"
expr_stmt   = expr
if_stmt     = "if" expr block ("else" (block | if_stmt))?
while_stmt  = "while" expr block
for_stmt    = "for" ident "in" expr block
return_stmt = "return" expr?
break_stmt  = "break"
continue_stmt = "continue"
```

`let mut` enables `:=`; assigning to an immutable variable is a type error.
`for` iterates over `[T]`, `Str` (by Char), and `range`/`[T]`-compatible
values.

## Logic

```ebnf
rel_decl    = "rel" ident "(" rel_params? ")" ("{" clause* "}")?
rel_params  = rel_param ("," rel_param)*
rel_param   = ident ":" type
clause      = goal ("or" goal)*
fact_decl   = "fact" ident "(" terms? ")"
table_decl  = "table" ident "/" int
goal        = atom | goal "and" goal | goal "or" goal
            | "not" goal | "cut" | "!" | "true"
            | expr "is" expr
atom        = ident "(" terms? ")" | ident
terms       = term ("," term)*
term        = literal | ident | "?" ident | "[" terms? "]"
            | "%{" (ident ":" term)* "}"
```

`rel` without a body declares a relation; `rel ... { ... }` adds clauses.
`fact` is a clause with an empty body. `table rel/arity` enables tabling;
`solve goal` and `query goal` are synonyms. `?var` in a query becomes a
field of the typed solution; unbound query variables are filtered out.

## Data files

A `.skn` project manifest is a standalone record literal, for example
`%{ name: "hello", entry: "src/main.kn" }`. It uses the same expression
grammar (records, lists, strings, numbers, and comments) but is parsed with
`pl_parser::parse_expression_source` rather than as a program. See
`docs/projects.md`.

## Limitations

- The grammar does not capture every diagnostic and contextual restriction
  (linearity, borrowing, `Send`/`Sync`, module visibility).
- Function types in parameters and closures that capture references have
  limited support in the native backend.
- `@send`/`@sync` are lexed, but their checking is not implemented for
  every declaration form.

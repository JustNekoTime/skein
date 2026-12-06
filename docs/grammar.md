# PL grammar

Эта грамматика описывает текущий парсер (`crates/pl-parser`). Она
расширяет эскиз из `docs/design.md` §4.9 и является ориентиром, а не
формальной спецификацией: при расхождении источником истины остаются
парсер и golden-тесты.

- Golden AST: `crates/pl-parser/tests/golden/grammar.pl`,
  `crates/pl-parser/tests/golden/grammar.ast`.
- Golden-тест также разбирает все `examples/*.pl`.

## Лексика

- Комментарии: `# ...` до конца строки.
- Идентификаторы: ASCII/Unicode буквы, цифры, `_`; не начинаются с цифры.
- Int: десятичный, с `_`; Float: `1.5`, `1e3`; Bool: `true`/`false`.
- Str: `"..."` с escape-последовательностями и интерполяцией `{name}`,
  `{name:spec}`; `{{`/`}}` — литеральные скобки.
- Char: `'a'`, `'\n'`, `'\u{1F600}'`.
- Bytes: `b"..."` с escape-последовательностями.
- Attributes: `@send`, `@sync` (лексер поддерживает; семантика — в
  type checker).
- Ключевые слова: `fn`, `async`, `spawn`, `await`, `let`, `mut`,
  `if`, `else`, `while`, `for`, `in`, `match`, `return`, `break`,
  `continue`, `type`, `linear`, `trait`, `impl`, `mod`, `use`, `pub`,
  `rel`, `fact`, `table`, `solve`, `query`, `not`, `is`, `and`, `or`,
  `cut`, `true`, `false`.

## Программа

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

`type_decl` принимает сумму вариантов, запись или алиас:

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

## Операторы

Приоритет от низкого к высокому:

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

Пайплайн `xs | map f | where p` — левоассоциативная цепочка ступеней.
Секции `\name`, `\expr`, `expr \` и `\expr` используются в пайплайнах.

## Выражения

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

Литералы: Int, Float, Bool, Str, Char, Bytes, `()`.
`expr?` — оператор распространения `Option`/`Result`.
`await expr` допускается только для `Task[T]`.
`spawn { ... }` создаёт задачу; `async fn` возвращает `Task[T]`.

## Паттерны

```ebnf
pattern     = "_" | ident | literal
            | "(" pattern ("," pattern)* ")"
            | "[" list_pattern "]"
            | "%{" record_pattern? "}"
            | path "(" pattern ("," pattern)* ")"
list_pattern = (pattern ("," pattern)*)? ("," ".." pattern?)?
record_pattern = (ident (":" pattern)? ("," ident (":" pattern)?)*)?
```

`..rest` в списках связывает остаток; `%{ name }` — сокращённая запись
поля. Литеральные паттерны: Int/Float/Bool/Str/Char.

## Операторы и инструкции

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

`let mut` разрешает `:=`; неизменяемая переменная с `:=` — ошибка типа.
`for` итерирует `[T]`, `Str` (по Char) и `range`/`[T]`-совместимые
значения.

## Логика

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

`rel` без тела объявляет отношение; `rel ... { ... }` добавляет клаузы.
`fact` — клауза с пустым телом. `table rel/arity` включает
таблицацию; `solve goal` и `query goal` — синонимы. `?var` в запросе
попадает в типизированное решение; несвязанные query-переменные
отфильтровываются.

## Ограничения

- Грамматика не фиксирует все диагностики и контекстные ограничения
  (линейность, заимствования, `Send`/`Sync`, видимость модулей).
- Function-типы в параметрах и замыкания с захватом ссылок имеют
  ограниченную поддержку в native backend.
- Attributes `@send`/`@sync` лексируются, но их проверка реализована
  не для всех форм объявлений.

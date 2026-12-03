# PL

Экспериментальный нативный язык программирования: конкатенативное ядро,
пайплайн-синтаксис, статические стек-эффекты, линейные типы, заимствование
и логическая подсистема.

**Статус:** M2d. Работает лексер, AST, парсер, tree-walking интерпретатор
и вывод типов: пайплайны, функции, `let`/`:=`, `if`, `match`, `for`/`while`,
ADT-конструкторы, `Result`/`Option` с `?`, записи, лямбды, секции,
числовые суффиксы, generic-функции, встроенные и пользовательские
`trait`/`impl` с динамической диспетчеризацией, row-полиморфные открытые
записи и проверка исчерпывающности `match`. 76 тестов;
`clippy -D warnings` чист. Линейность, логика, кодогенерация и линкер —
в следующих milestone'ах.

Ключевые решения: нативная компиляция через Cranelift, собственный ELF-линкер,
без libc и `unsafe`; статические стек-эффекты, аффинные + `linear`-типы,
заимствование; async + multicore work-stealing с явными `Send`/`Sync`;
логика с cut и табилизацией. Числовые суффиксы (`1u8`), `Send`/`Sync`,
потоки и логические объявления пока только в дизайне — их реализация
в M2/M5/M6.

- Дизайн: [docs/design.md](docs/design.md)
- Рабочее имя: PL (будет заменено)

## Сборка

```sh
cargo build
cargo test
```

## CLI

```sh
cargo run -p pl-cli -- lex examples/hello.pl
cargo run -p pl-cli -- parse examples/hello.pl
cargo run -p pl-cli -- check examples/pipeline.pl
cargo run -p pl-cli -- run examples/hello.pl
cargo run -p pl-cli -- run examples/pipeline.pl
```

```sh
pl check examples/generics.pl
# identity: [T](T) -> T
# pair: [A, B](A, B) -> (A, B)
# max_of: [T: Ord](T, T) -> T
# double: [T: Add](T) -> T

pl check examples/open_records.pl
# name_of: [R](%{name: Str, ..R}) -> Str

pl check examples/traits.pl
# render: [T: Pretty](T) -> Str
```

`pl check` проверяет типы и печатает сигнатуры функций.
`pl run` выполняет программу в интерпретаторе; аргументы после пути
попадают в `main(args: [Str])`.

## Ограничения M2d

- Пайплайны типизируются value-threaded, полные row-полиморфные
  стек-эффекты — M2e.
- Открытые записи поддерживают типичный случай «открытая запись против
  закрытой»; объединение двух открытых записей с разными наборами полей
  пока ограничено.
- Пользовательские типажи поддерживают один параметр, concrete impl'ы
  (primitive/ADT без параметров) и уникальные имена методов.
- Нет generic `impl`, default-методов, associated types и negative impl.
- `sum`, `abs`, `int`, `float` пока не перегружены для всех числовых типов.
- Generic-функции лучше аннотировать возвращаемым типом; иначе вывод
  возврата остаётся мономорфным.

## Структура

```text
crates/
  pl-lexer/    # токены, spans, лексер
  pl-ast/      # AST
  pl-parser/   # рекурсивный спуск, диагностики
  pl-types/    # M2a: HM-вывод, ADT, записи, numeric suffixes
  pl-interp/   # M1 tree-walking интерпретатор
  pl-cli/      # CLI: lex / parse / check / run
docs/
  design.md    # дизайн языка и архитектура
examples/
  hello.pl
  pipeline.pl
  factorial.pl
  match.pl
  loops.pl
  adt.pl
  result.pl
  option.pl
  numeric.pl
  generics.pl
  open_records.pl
  traits.pl
crates/pl-parser/tests/
  examples.rs  # все примеры обязаны парситься
```

## Ближайшие шаги

- [x] M1: tree-walking интерпретатор, `hello.pl`, пайплайны, `match`.
- [x] M1.5: `for`/`while`, ADT-конструкторы, `Result`/`Option` + `?`.
- [x] M2a: числовые суффиксы, HM-вывод, ADT/записи/алиасы, `pl check`.
- [x] M2b: generic-функции и встроенные trait-границы.
- [x] M2c: row-полиморфные открытые записи и проверка исчерпывающности.
- [x] M2d: пользовательские `trait`/`impl` с динамической диспетчеризацией.
- [ ] M2e: row-полиморфные стек-эффекты (после stack IR).
- [ ] M3: линейность и заимствование.
- [ ] M4: Cranelift + собственный ELF-линкер.
- [ ] M5: логика с cut и табилизацией.
- [ ] M6: async + multicore work-stealing.

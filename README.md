# PL

Экспериментальный нативный язык программирования: конкатенативное ядро,
пайплайн-синтаксис, статические стек-эффекты, линейные типы, заимствование
и логическая подсистема.

**Статус:** M3g. Работает лексер, AST, парсер, tree-walking интерпретатор
и вывод типов: пайплайны, функции, `let`/`:=`, `if`, `match`, `for`/`while`,
ADT-конструкторы, `Result`/`Option` с `?`, записи, лямбды, секции,
числовые суффиксы, generic-функции, пользовательские `trait`/`impl`,
открытые записи и проверка исчерпывающности. Move-семантика,
`&T`/`&mut T`/`*`, linear ADT/записи, мерж веток, возврат ссылок,
NLL в циклах/копиях/лямбдах, вложенный borrow splitting по полям
и индексам, file streaming и запись в позицию. 127 тестов;
`clippy -D warnings` чист. Логика, кодогенерация и линкер — в следующих
milestone'ах.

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

pl check examples/borrow.pl
# add_one: (&Int) -> Int

pl check examples/linear.pl
# consume: (Token) -> u64

pl check examples/borrow_mut.pl
# main: () -> ()

pl check examples/linear_record.pl
# consume: (Linear<%{id: u64}>) -> u64

pl check examples/return_ref.pl
# identity_ref: (&Int) -> &Int

pl check examples/file_api.pl
# main: () -> ()

pl check examples/file_write.pl
# main: () -> ()

pl check examples/borrow_split.pl
# main: () -> ()

pl check examples/file_stream.pl
# main: () -> ()

pl check examples/borrow_nested.pl
# main: () -> ()

pl check examples/file_insert.pl
# main: () -> ()
```

`pl check` проверяет типы и печатает сигнатуры функций.
`pl run` выполняет программу в интерпретаторе; аргументы после пути
попадают в `main(args: [Str])`.

## Ограничения M3g

- Пайплайны типизируются value-threaded, полные row-полиморфные
  стек-эффекты — M2e/M4.
- NLL покрывает прямые ссылки, копии, циклы и сохранённые лямбды;
  экзотические control-flow и утекающие замыкания консервативны.
- Borrow splitting: вложенные поля и литеральные индексы; динамические
  индексы и строки пока нет.
- Move-состояние мержится по `if`/`match`; в циклах линейное потребление
  отклоняется.
- Generic-параметры `T` считаются Copy.
- Linear-запись должна быть аннотирована: `let t: Ticket = %{...}`.
- `write` вставляет в текущую позицию; режимы truncate/overwrite не заданы.
- `sum`, `abs`, `int`, `float` не перегружены для всех числовых типов.

## Структура

```text
crates/
  pl-lexer/    # токены, spans, лексер
  pl-ast/      # AST
  pl-parser/   # рекурсивный спуск, диагностики
  pl-types/    # M2–M3a: HM, ADT, traits, records, move/linear/borrow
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
  borrow.pl
  borrow_mut.pl
  linear.pl
  linear_record.pl
  return_ref.pl
  file_api.pl
  file_write.pl
  file_stream.pl
  file_insert.pl
  borrow_split.pl
  borrow_nested.pl
  nll.pl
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
- [x] M3a: move-семантика, `&`/`&mut`/`*`, linear ADT, borrow checker.
- [x] M3b: мерж веток, запись через `&mut`, linear-записи.
- [x] M3c: возврат ссылок из ref-параметров (elided lifetimes).
- [x] M3d: явные `'a`, NLL-lite, linear File API.
- [x] M3e: NLL для сохранённых ссылок, File write.
- [x] M3f: borrow splitting по полям, file streaming.
- [x] M3g: NLL в циклах/копиях/лямбдах, вложенный splitting, write в позицию.
- [ ] M4: Cranelift, stack IR, ELF-линкер, первый нативный бинарник.
- [ ] M4: Cranelift + собственный ELF-линкер.
- [ ] M5: логика с cut и табилизацией.
- [ ] M6: async + multicore work-stealing.

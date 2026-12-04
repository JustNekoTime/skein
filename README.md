# PL

Экспериментальный нативный язык программирования: конкатенативное ядро,
пайплайн-синтаксис, статические стек-эффекты, линейные типы, заимствование
и логическая подсистема.

**Статус:** M3c. Работает лексер, AST, парсер, tree-walking интерпретатор
и вывод типов: пайплайны, функции, `let`/`:=`, `if`, `match`, `for`/`while`,
ADT-конструкторы, `Result`/`Option` с `?`, записи, лямбды, секции,
числовые суффиксы, generic-функции, пользовательские `trait`/`impl`,
открытые записи и проверка исчерпывающности. Move-семантика,
`&T`/`&mut T`/`*`, запись через `&mut`, linear ADT и linear-записи,
мерж веток и возврат ссылок из ref-параметров. 99 тестов;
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
```

`pl check` проверяет типы и печатает сигнатуры функций.
`pl run` выполняет программу в интерпретаторе; аргументы после пути
попадают в `main(args: [Str])`.

## Ограничения M3c

- Пайплайны типизируются value-threaded, полные row-полиморфные
  стек-эффекты — M3d.
- Лайфтаймы неявные (elision): вернуть ссылку можно только напрямую
  из ref-параметра. Явных `'a`, NLL и borrow splitting нет — M3d.
- Заимствования лексические, до конца блока.
- Move-состояние мержится по `if`/`match`; в циклах линейное потребление
  отклоняется.
- Generic-параметры `T` считаются Copy.
- Linear-запись должна быть аннотирована: `let t: Ticket = %{...}`.
- Открытые записи: объединение двух открытых записей с разными полями
  ограничено.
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
- [ ] M3d: явные lifetimes, NLL, borrow splitting по полям.
- [ ] M4: Cranelift + собственный ELF-линкер.
- [ ] M5: логика с cut и табилизацией.
- [ ] M6: async + multicore work-stealing.

# PL

Экспериментальный нативный язык программирования: конкатенативное ядро,
пайплайн-синтаксис, статические стек-эффекты, линейные типы, заимствование
и логическая подсистема.

**Статус:** M3a. Работает лексер, AST, парсер, tree-walking интерпретатор
и вывод типов: пайплайны, функции, `let`/`:=`, `if`, `match`, `for`/`while`,
ADT-конструкторы, `Result`/`Option` с `?`, записи, лямбды, секции,
числовые суффиксы, generic-функции, пользовательские `trait`/`impl`,
открытые записи и проверка исчерпывающности. Добавлены move-семантика,
`&T`/`&mut T`, `*`, проверка use-after-move, конфликтов заимствований
и linear-типов. 89 тестов; `clippy -D warnings` чист. Логика,
кодогенерация и линкер — в следующих milestone'ах.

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
```

`pl check` проверяет типы и печатает сигнатуры функций.
`pl run` выполняет программу в интерпретаторе; аргументы после пути
попадают в `main(args: [Str])`.

## Ограничения M3a

- Пайплайны типизируются value-threaded, полные row-полиморфные
  стек-эффекты — M3b.
- Заимствования лексические: borrow живёт до конца блока; лайфтаймов
  и возврата ссылок из функций пока нет.
- `linear type` поддерживает только ADT (sum types), не записи/алиасы.
- Generic-параметры `T` в M3a считаются Copy; линейность проверяется
  для конкретных типов.
- Ветвления `if`/`match` не мержат move-состояние: ownership-анализ
  последовательный и местами консервативный.
- Интерпретатор моделирует ссылки как read-only снимки; записи через
  `&mut` и `*r := ...` пока нет.
- Открытые записи: объединение двух открытых записей с разными полями
  ограничено.
- `sum`, `abs`, `int`, `float` не перегружены для всех числовых типов.
- Generic-функции лучше аннотировать возвращаемым типом.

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
  linear.pl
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
- [ ] M3b: lifetimes, возврат ссылок, мерж веток, linear-записи.
- [ ] M4: Cranelift + собственный ELF-линкер.
- [ ] M5: логика с cut и табилизацией.
- [ ] M6: async + multicore work-stealing.

# PL

Экспериментальный нативный язык программирования: конкатенативное ядро,
пайплайн-синтаксис, статические стек-эффекты, линейные типы, заимствование
и логическая подсистема.

**Статус:** ранний скелет. Работает лексер, AST и парсер ядра языка,
18 тестов; `clippy -D warnings` чист. Интерпретатор, типы, кодогенерация
и линкер — в следующих milestone'ах.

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
```

`pl run` пока заглушка: интерпретатор появится в M1.

## Структура

```text
crates/
  pl-lexer/    # токены, spans, лексер
  pl-ast/      # AST
  pl-parser/   # рекурсивный спуск, диагностики
  pl-cli/      # CLI: lex / parse / run
docs/
  design.md    # дизайн языка и архитектура
examples/
  hello.pl
  pipeline.pl
crates/pl-parser/tests/
  examples.rs  # все примеры обязаны парситься
```

## Ближайшие шаги

1. Tree-walking интерпретатор (M1): `hello.pl`, пайплайны, `match`.
2. Golden-тесты парсера и диагностик.
3. Вывод стек-эффектов и HM-типов (M2).
4. Линейность и заимствование (M3).
5. Cranelift + собственный ELF-линкер (M4).
6. Async + multicore work-stealing (M6).

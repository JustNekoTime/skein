# PL 0.1 — release checklist

Версия `0.1.0` — первый публичный срез языка PL. Это статически
типизированный интерпретатор с нативным x86-64/ARM64 бэкендом,
а не полный production-runtime.

## Что входит

- Лексер, парсер, AST, диагностики с file:line:column и span.
- HM-вывод типов, ADT, записи, trait/impl, generic, stack effects.
- Move/borrow/NLL, линейные типы, `&`/`&mut`.
- Интерпретатор: пайплайны, `spawn`/`await`, `async fn`, `Chan`,
  `Mutex`/`RwLock`/`Shared`, логика с cut и таблизацией.
- Stdlib интерпретатора: fs/bytes/ELF/text/fmt.
- Нативный бэкенд: Cranelift, собственный ELF-линкер, x86-64 и ARM64,
  `.text/.data/.bss/.runtime/.heap/.symtab/.strtab`.
- ELF-символы функций (`nm`, `readelf -s`).
- Native backtrace через shadow stack (4096 кадров) с file:line:column.
- Call stack интерпретатора при runtime-ошибке.
- Native list/or-паттерны, пустые списки с типом, checked add/sub/mul/
  div/mod/shift.
- Модульная видимость функций: `mod`/`use`/`pub`; `pl run` проверяет
  типы по умолчанию (`--no-check` отключает).
- Cooperative `cancel(task)` и nonblocking TCP
  (`tcp_accept_opt`/`tcp_read_opt`).
- DWARF v4 line info (`.debug_info/.debug_abbrev/.debug_line`),
  `readelf`/`addr2line` работают.
- Демо: калькулятор, ELF-патчер, async, TCP echo, логика.

## Проверка перед релизом

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test

for file in examples/*.pl; do
  cargo run -q -p pl-cli -- check "$file"
  cargo run -q -p pl-cli -- run "$file" --threads 3
done

for target in x86_64 aarch64; do
  cargo run -q -p pl-cli -- build examples/native_hello.pl \
    --target "$target" -o "/tmp/pl-native-$target"
done
qemu-aarch64-static /tmp/pl-native-aarch64
```

## Сборка

```sh
cargo build --release -p pl-cli
./target/release/pl --version
# pl 0.1.0
```

## Известные ограничения 0.1

- Native-бэкенд поддерживает не весь язык: нет логики и ELF,
  stdlib text частично; Float/Char/Bytes/fs/nested ADT,
  последовательный async,
  Str/Int/Bool/Char/Float/Bytes-интерполяция и Int-format specs есть.
- Нативный backtrace есть: shadow stack имён функций, panic печатает
  кадры с `file:line:column`. Есть DWARF v4 line info и `.symtab`/
  `.strtab`; разметка — по началам функций.
- Модульная видимость enforced для функций, типов, типажей и вариантов;
  методы типажей остаются глобальными именами.
- `pl run` работает через интерпретатор; `pl build` — нативный путь.
- Native-интерполяция поддерживает Int-format specs, но не Float-format specs.
- `cancel` прерывает blocking TCP через epoll reactor, но не fs.
- envp/auxv/TLS и фатальные сигналы есть; auxv/TLS не выведены в stdlib.
- TCP: есть nonblocking-примитивы, cooperative cancel, общий epoll
  reactor с eventfd и отмена blocking TCP; blocking pool нет.
- stdlib реализован встроенными функциями, без пакетов/namespace.
- Глубина вызовов интерпретатора ограничена `MAX_CALL_DEPTH = 512`.

# PL

Экспериментальный нативный язык программирования: конкатенативное ядро,
пайплайн-синтаксис, статические стек-эффекты, линейные типы, заимствование
и логическая подсистема.

**Статус:** M10f завершён + native parity (stdlib, pipelines/lambdas, Option/Result/`?`, tuples, nested lists, generic ADTs/functions, traits, modules, open records, stack effects, file handles, TCP, Chan/Shared/Mutex, print, references/borrowing, aggregate show/str, shared-arena chunk recycling, native Drop/free-list, full native ownership for handles/aggregates/containers/spawn, boxed locals, owned &temp refs and text temporaries, native TCP epoll cancellation, allocator magazine/coalescing, shared epoll reactor/eventfd, multi-error diagnostics/error codes, @send/@sync, function pointers, namespace aliases, top-down positive SLG, non-capturing native lambdas, clone/borrow builtins, base64/hexdump examples, stdin bytes); M2e/M4/M5/M6/M7/M8/M9 закрыты. Работает лексер, AST, парсер, tree-walking интерпретатор
и вывод типов: пайплайны, функции, `let`/`:=`, `if`, `match`, `for`/`while`,
ADT-конструкторы, `Result`/`Option` с `?`, записи, лямбды, секции,
числовые суффиксы, generic-функции, пользовательские `trait`/`impl`,
открытые записи и проверка исчерпывающности. Move-семантика,
`&T`/`&mut T`/`*`, linear ADT/записи, мерж веток, возврат ссылок,
NLL в циклах/копиях/лямбдах, вложенный borrow splitting по полям
и индексам, file streaming и запись в текущую позицию.

## Установка

```sh
cargo build --release --locked -p pl-cli
./target/release/pl --version

# или в ~/.local
./scripts/install.sh

# release-тарбол + checksum
./scripts/package.sh
```

Подробности, версионирование, состав артефактов и release-чеклист:
[docs/release.md](docs/release.md). Полная проверка: `./scripts/verify.sh`
(313 тестов, clippy, все примеры native x86-64/ARM64).

M4a добавляет core IR (`pl-ir`), Cranelift-кодогенерацию (`pl-codegen`)
и собственный минимальный ELF-линкер: `pl build` собирает статический
x86-64 ELF без libc и системного `ld`. Нативно работают Int, Bool, `()`,
функции, рекурсия, `let`/`:=`, `if`, `while`, `break`/`continue`,
`println(Str)`, `println(Int)` и `println(Bool)`; `_start`, `write` и `exit` —
syscall-заглушки. ELF разделён на RX-код, RW-данные и RW runtime/heap.
Появился bump-аллокатор на 16 MiB и настоящие `Str`-значения: литералы,
`+`, `len`, `==`/`!=` и печать переменных. Нативные списки `[Int]`/`[Bool]`/
`[Str]` поддерживают литералы, `+`, индексацию, `len` и `for`.
Записи с полями `Int`/`Bool`/`Str` аллоцируются в heap, поля читаются
по layout'у; записи можно передавать и возвращать. Мономорфные ADT
получили tag+payload, конструкторы и `match` по вариантам, литералам,
Bool, записям и guard'ам. `main(args: [Str])` получает argv, `panic`
печатает сообщение в stderr и завершает процесс с кодом 101; `exit(code)`
завершает процесс с заданным кодом. ELF получил таблицу секций
`.text/.data/.bss/.runtime/.heap/.shstrtab`.
`clippy -D warnings` чист. `pl build --release` включает Cranelift
opt_level=speed; `--target aarch64` собирает статический ARM64 ELF
с AArch64 syscall-заглушками. M4 acceptance выполнен: нативные hello,
арифметика, списки и строки на x86-64 и ARM64, `ldd` пуст,
`readelf` видит корректные LOAD и секции. M2e добавляет
row-полиморфные стек-эффекты пайплайнов, generic `impl`,
default-методы и перегрузку `sum`/`abs`/`int`/`float`.
M5 добавляет `rel`/`fact`/`table`, `solve`, унификацию с occurs check,
DFS, cut, `not`, `is`, typed solutions и таблизацию ancestor/грамматики.
M6a/M6b добавляет `spawn`/`await`, `async fn`, пул воркеров,
`pl run --threads N`, `sleep(ms)` и каналы `Chan[T]` с `send`/`recv`.
Добавлены work-stealing пул (per-worker deque + steal), `Mutex`/`RwLock`/
`Shared` (`mutex_get`/`mutex_set`/`mutex_update`, `rw_read`/`rw_write`,
`shared_get`) и минимальный TCP API (`tcp_listen`/`tcp_accept`/
`tcp_read`/`tcp_read_line`/`tcp_write`/`tcp_close`).
M7 добавляет stdlib интерпретатора: `read_file`/`write_file`/
`read_file_bytes`/`write_file_bytes`/`read_stdin_bytes`, `Bytes` с `bytes_len`/`bytes_get`/
`bytes_slice`/`bytes_concat`/`bytes_patch`, `read_u32_le`/`write_u32_le`/
`read_u64_le`/`write_u64_le`, `elf_is_valid`/`elf_section_exists`/
`elf_section_offset`/`elf_section_size`/`elf_section_addr`, text-функции
(`trim`/`split`/`replace`/`slice`/`parse_int`/`parse_float`/...),
`fmt_hex`/`fmt_bin`/`fmt_fixed` и демо `calculator.pl`/`elf_patch.pl`.
M8 добавляет release-polish: ELF `.symtab`/`.strtab` с именами функций,
call stack интерпретатора при runtime-ошибке, подсветку всего span
в диагностиках, подсказки ближайших имён/типов, `pl --version`
и [docs/release.md](docs/release.md).
M9 добавляет native backtrace: теневой стек имён функций в runtime,
`pl_trace_enter`/`pl_trace_leave`, символы и `file:line:column` в кадрах;
работает на x86-64 и ARM64.
M10 добавляет module visibility для функций, типов, типажей и вариантов (`mod`/`use`/`pub`),
кооперативную отмену задач (`cancel`), nonblocking TCP
(`tcp_accept_opt`/`tcp_read_opt`), DWARF v4 line info, native `Char`
с UTF-8 и Str-интерполяцию
(`.debug_info/.debug_abbrev/.debug_line`). `pl run` по умолчанию
проверяет типы; `--no-check` отключает это. 273 теста; native stdlib/logic, параллельный async и blocking pool реализованы, ограничения ниже.

Ключевые решения: нативная компиляция через Cranelift, собственный ELF-линкер,
без libc и `unsafe`; статические стек-эффекты, аффинные + `linear`-типы,
заимствование; async + multicore work-stealing с явными `Send`/`Sync`;
логика с cut и табилизацией; `Task`/`spawn`/`await`, пул воркеров,
`Chan[T]`, `Mutex`/`RwLock`/`Shared`, TCP echo и stdlib для fs/bytes/
ELF/text/fmt, release-polish, ELF-символы, native backtrace, модули функций,
отмена, nonblocking TCP и DWARF уже работают.
Дальше — общие ограничения (UTF-8/ELF) и новые фичи.

- Дизайн: [docs/design.md](docs/design.md)
- Релиз: [docs/release.md](docs/release.md)
- Аудит ограничений: [docs/limitations-audit.md](docs/limitations-audit.md)
- Журнал M10: [docs/m10-log.md](docs/m10-log.md)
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
cargo run -p pl-cli -- build examples/native_hello.pl -o /tmp/pl-hello
/tmp/pl-hello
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

pl check examples/borrow_dynamic.pl
# main: () -> ()

pl check examples/linear_loop.pl
# consume: (Linear<%{id: u64}>) -> u64
# main: () -> ()

pl check examples/file_write_modes.pl
# main: () -> ()

pl check examples/stack_effects.pl --effects
# sub: (Int, Int) -> Int
#   effect: (..a Int Int -- ..a Int)
# main: () -> ()
#   effect: (..a -- ..a ())

pl check examples/generic_impl.pl
# main: () -> ()

pl check examples/numeric_overload.pl
# magnitude: [T: Num](T) -> T
# total: [T: Sum]([T]) -> T
# main: () -> ()

pl run examples/logic_ancestor.pl
# Bob
# Carol

pl run examples/logic_grammar.pl
# 2
# 4

pl run examples/async_tasks.pl --threads 4
# 107
# 42

pl run examples/async_parallel.pl --threads 3

pl run examples/async_channel.pl --threads 2
# 42

pl run examples/shared_state.pl --threads 2
# 2
# hello
# shared

pl run examples/modules.pl
# 12
# 9
# square

pl run examples/network/echo_server.pl
# клиент: nc 127.0.0.1 45678

pl run examples/calculator.pl "2 + 3 * (4 - 1)"
# 2 + 3 * (4 - 1)
# 11

pl run examples/elf_patch.pl
# patched .comment at 0x... -> /tmp/pl_elf_patch_demo.elf

pl --version
# pl 0.1.0

pl build examples/native_hello.pl -o /tmp/pl-native-hello
# build ok: /tmp/pl-native-hello
readelf --debug-dump=decodedline /tmp/pl-native-hello
addr2line -e /tmp/pl-native-hello 0x4014f6
pl build examples/native_arith.pl --release -o /tmp/pl-native-arith
# build ok: /tmp/pl-native-arith

pl build examples/native_hello.pl --target aarch64 -o /tmp/pl-native-arm
qemu-aarch64-static /tmp/pl-native-arm
# hello, native pl

/tmp/pl-native-hello
# hello, native pl

pl build examples/native_arith.pl -o /tmp/pl-native-arith
/tmp/pl-native-arith
# 120
# 15
```

`pl check` проверяет типы и печатает сигнатуры функций.
`pl run` выполняет программу в интерпретаторе; аргументы после пути
попадают в `main(args: [Str])`.
`pl build` проходит парсер, type checker, lowering в core IR, Cranelift
и собственный ELF-линкер; результат — статический исполняемый файл.

## Ограничения M3

- Пайплайны типизируются row-полиморфными стек-эффектами:
  значения копятся на стеке, ступени потребляют верхние значения,
  `..a` сохраняется. Native lowering'ит `map`/`where`/`fold`/`each`,
  секции и `\\name`, но row-полиморфные стек-эффекты (`add`/`dup`)
  пока только в интерпретаторе.
- Модули (`mod`/`use`) пока не имеют настоящей видимости: имена
  сосуществуют глобально; `pub` парсится, но не ограничивает доступ.
- NLL покрывает прямые ссылки, копии, циклы, `if`/`match` и сохранённые
  лямбды; сложный control-flow консервативен, замыкания с ссылками
  нельзя вернуть из функции.
- Borrow splitting: вложенные поля и индексы; динамический индекс
  конфликтует с любым другим заимствованием того же корня.
- Строки индексируются по байтам с проверкой границы UTF-8; `&mut`
  на индекс строки запрещён.
- Move-состояние мержится по `if`/`match`; linear можно потребить
  в `while true { ...; break }`, обычные циклы консервативны.
- `return` проверяет, что linear-значения в области видимости потреблены.
- Generic-параметры `T` считаются Copy.
- Linear-запись должна быть аннотирована: `let t: Ticket = %{...}`.
- `write` пишет в текущую позицию; `append` и `truncate` задают режим;
  `seek` за конец файла отклоняется.
- `sum`, `abs`, `int`, `float` не перегружены для всех числовых типов.

## Ограничения M4b

- Нативно поддерживаются `Int`, `Bool`, `Char`, `Str`, `Bytes`, списки
  (включая `[[T]]`), записи, мономорфные и generic ADT, tuple,
  пайплайны/лямбды, `Option`/`Result`/`?`, file handles.
- В native-`match` поддержаны ADT-, tuple-, list-, or- и литеральные
  паттерны; guard при неудаче уходит в fallback.
- `panic` даёт код 101, `exit(code)` — заданный код 0..255.
- Аргументы `main` — `[Str]`; argv[0] отбрасывается, окружение не передаётся.
- Вывод перед `exit`/`panic` теперь не теряется ни в интерпретаторе, ни в native.
- Списки и записи поддерживают вложенные элементы; пустые литералы
  работают при известном типе (аннотация/параметр).
- Native-интерполяция поддерживает Str/Int/Bool/Char/Float/Bytes,
  `{{`/`}}` и Int-format specs (`{n:08x}`).
- Все целые в native — 64-битные; суффиксы ширины пока игнорируются.
- Add/sub/mul/div/mod и сдвиги в native проверяются и печатают
  `panic`-диагностику; `i8`/`i16`/`i32`/`u*` по-прежнему 64-битные.
- `println`/`print` нативно печатают скаляры, `Bytes`, tuple, записи,
  списки и ADT; `show`/`str` строят строку для этих же типов.
  Интерполяция поддерживает скаляры, Int-format specs (`x`/`X`/`b`/`o`,
  zero-padding) и `b"..."` для Bytes.
- ELF разделён на RX-код, RW-данные и RW runtime/heap; section headers
  `.text/.data/.bss/.runtime/.heap/.symtab/.strtab/.shstrtab` уже есть.
- ARM64 поддержан для всего текущего нативного подмножества (проверяется
  через qemu-aarch64).
- DWARF/line info, envp/auxv, статический TLS и фатальные обработчики сигналов уже есть.
- Аллокатор — per-process free-list + bump; task-чанки переиспользуются
  через арену, native Drop освобождает owned heap-значения. Shared-arena
  deep-copy значения живут до конца процесса.
- Рантайм — `_start`, `write`, `exit`, печать, heap, argv/envp/auxv,
  TLS, сигналы и `panic`; unwinding нет, panic-backtrace через shadow
  stack добавлен в M9.
- Целевые платформы — Linux x86-64 и ARM64; envp/auxv, TLS и
  фатальные сигналы добавлены в M10f.9.
- `pl run` по-прежнему использует интерпретатор, `pl build` — нативный путь.

## Ограничения M5

- Позитивные страты таблизации используют top-down SLG с
  suspension/resumption и answer restraint; страты с `cut`/`not`
  остаются на SCC-level bottom-up fallback. Для `ancestor` и грамматик
  этого достаточно.
- `query goal` работает как алиас `solve goal`.
- Trailing `?`-переменные типизируются как поля решения; unbound
  query-переменные отфильтровываются.
- Отношения чистые: I/O, мутации и линейные значения внутри logic-клауз
  отсутствуют по построению.
- Native-бэкенд lowering'ит статические `solve` в `[record]`; движок
  вынесен в `pl-logic`.

## Ограничения M6

- Пул work-stealing на уровне задач (per-worker deque + steal), но не
  stackless-корутин: миграция не происходит внутри `await`.
- `Task` линейный: handle нужно `await`-ить; задача без await — ошибка.
- `Mutex`/`RwLock` API упрощён: `get`/`set`/`update`, без guard-объектов;
  `Shared` неизменяемый.
- `tcp_accept`/`tcp_read`/`tcp_read_line`/`tcp_write` прерываются `cancel` через постоянный epoll reactor с eventfd.
- Native async fork-based: `spawn`/`async fn` выполняются в отдельных
  процессах, результаты передаются через pipe.
- `--threads N` задаёт число воркеров; по умолчанию — available_parallelism.

## Ограничения M7

- Stdlib реализован встроенными функциями интерпретатора, а не модулями
  `pl-std`; namespaces поддерживают `mod`/`use`/`pub`, групповые
  импорты и алиасы, но без runtime-объектов модулей.
- `Bytes` — аффинный тип: читающие функции принимают `&Bytes`, а
  преобразующие (`bytes_patch`, `write_u32_le`, ...) возвращают новый
  `Bytes`; это копия, а не in-place мутация.
- ELF-парсер поддерживает только ELF64 little-endian и таблицу секций;
  program headers, релокации и запись in-place не реализованы.
  `elf_patch.pl` пишет копию в `/tmp` и не запускает пропатченный файл.
- `read_file`/`write_file` работают с UTF-8 `Str`; произвольные байты —
  через `read_file_bytes`/`write_file_bytes`.
- Калькулятор поддерживает целочисленные `+`, `-`, `*`, `/`, унарный
  минус и скобки в одной строке; Float не поддерживается. Деление на
  ноль — `panic`.
- `pl run` выполняет интерпретатор в потоке с увеличенным стеком
  (128 MiB); глубокая рекурсия ограничена `MAX_CALL_DEPTH = 512` и
  даёт диагностику «переполнение стека вызовов».
- Native-бэкенд lowering'ит ELF-секции, endian, fs/Bytes и text/fmt;
  async — fork-based. `pl build` без `--target` выбирает архитектуру
  хоста; ARM64-бинарь можно собрать на x86-64 и запустить на Termux.

## Ограничения M8

- ELF-символы (`.symtab`/`.strtab`) дают имена функций для `nm`/`readelf`;
  DWARF/line tables добавлены в M10c.
- Backtrace интерпретатора указывает на объявление функции, а не на
  точную инструкцию.
- Диагностика собирает несколько независимых ошибок за `pl check`
  (по объявлениям/функциям), печатает span/suggestion и стабильные
  коды `PL0001/PL0002/PL0100/PL0101/PL0103/PL0105/PL0106/PL0107/PL0200/PL0300/PL0301`;
  внутри функции собирает ошибки на statement-уровне.
- Модульная видимость enforced с M10d.
- Native ELF/text/logic lowering'ятся; async fork-based, blocking pool
  реализован.
- TCP: nonblocking-примитивы, общий epoll reactor с eventfd и
  blocking pool для fs.

## Ограничения M9

- Native backtrace хранит имена в shadow stack (4096 кадров) и печатает
  их при `panic`; это не DWARF и не восстановление стека по frame pointers.
- Глубина native-стека ограничена 4096 кадрами; при переполнении новые
  кадры молча не добавляются.
- Имена кадров передаёт `pl build`; при прямом вызове codegen без
  `trace_names` печатаются только имена функций.
- DWARF line tables добавлены в M10c; native ELF/logic и параллельный
  async закрыты в M10f.

## Ограничения M10

- Модульная видимость enforced для функций, типов, типажей и вариантов;
  методы типажей остаются глобальными именами.
- `cancel` прерывает blocking TCP через общий epoll reactor и
  eventfd; blocking fs-вызовы отменяются через blocking pool/SIGTERM
  (сам fs-поток доигрывает).
  Native TCP держит один epoll-fd на процесс, cached registration
  (MOD → DEL+ADD) и eventfd-пробуждение; без eventfd остаётся
  5 ms polling, с ним — 1 s fallback.
- `tcp_accept_opt`/`tcp_read_opt` — nonblocking-примитивы; общий
  epoll reactor используется в blocking-вариантах.
- DWARF размечает начала функций, а не каждую инструкцию; variable
  locations и DWARF expressions отсутствуют.
- Native async fork-based: heap в общей mmap-арене, поэтому значения
  видны между задачами; Task-метаданные — в per-process слотах. Чанки
  задач возвращаются в free-list и переиспользуются.
- Native `solve` вычисляется статически; non-ground `not` разрешён как
  negation-as-failure.
- Native Drop освобождает owned-значения в per-process heap (строки,
  списки, записи, ADT, параметры, неиспользованные локали), handle-блоки
  `Shared`/`Mutex`/`RwLock`/`Chan` и boxed-локали функций с refs.
  Handle в агрегатах/контейнерах/`spawn` клонируются с refcount;
  getters копируют в heap, set/write/recv/update освобождают старое
  arena-значение; list-builtins освобождают/клонируют элементы;
  `ListConcat`/`StrConcat` освобождают временные контейнеры/строки.
  Native TCP использует общий epoll-fd с cached registration и
  eventfd-пробуждение при `cancel`; без eventfd — 5 ms polling,
  с ним — 1 s fallback. `cancel` даёт задаче до 20 ms на
  кооперативный выход, затем SIGTERM; fs-вызовы по-прежнему не
  прерываются. Allocator: per-task magazine ≤256 B и
  address-ordered free-list с two-sided coalescing/top-rewind;
  shared arena — sorted free-list с coalescing.
- Native text: `slice` проверяет UTF-8 boundaries, `trim` и
  `split_whitespace` понимают Unicode whitespace; `split("")` и
  `replace("", ...)` совпадают с Rust.

## Структура

```text
crates/
  pl-lexer/    # токены, spans, лексер
  pl-ast/      # AST
  pl-parser/   # рекурсивный спуск, диагностики
  pl-types/    # M2–M8: HM, ADT, traits, records, move/linear/borrow/NLL, stdlib
  pl-interp/   # M1–M8 tree-walking интерпретатор, async, logic, stdlib, trace
  pl-ir/       # M4a: core IR и lowering из AST
  pl-codegen/  # Cranelift, x86-64/ARM64 syscall/backtrace, DWARF, ELF-линкер
  pl-cli/      # CLI: lex / parse / check / run / build
docs/
  design.md    # дизайн языка и архитектура
  release.md   # release checklist 0.1
  limitations-audit.md  # найденные ограничения и фиксы
  m10-log.md   # журнал M10: что/зачем/что дало/время
examples/
  hello.pl
  base64.pl
  hexdump.pl     # file/stdin, offset, hex, ASCII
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
  file_write_modes.pl
  borrow_split.pl
  borrow_nested.pl
  borrow_dynamic.pl
  linear_loop.pl
  nll.pl
  native_hello.pl
  native_arith.pl
  native_adt.pl
  native_strings.pl
  stack_effects.pl
  generic_impl.pl
  numeric_overload.pl
  logic_ancestor.pl
  logic_features.pl
  logic_grammar.pl
  async_tasks.pl
  async_parallel.pl
  async_channel.pl
  shared_state.pl
  modules.pl
  calculator.pl
  elf_patch.pl
  network/echo_server.pl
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
- [x] M2e: row-полиморфные стек-эффекты, generic impl/default-методы,
  перегрузка sum/abs/int/float.
- [x] M2e-polish: видимость `mod`/`use` (M10d); namespaces — qualified-имена, групповые импорты и алиасы.
- [x] M3a: move-семантика, `&`/`&mut`/`*`, linear ADT, borrow checker.
- [x] M3b: мерж веток, запись через `&mut`, linear-записи.
- [x] M3c: возврат ссылок из ref-параметров (elided lifetimes).
- [x] M3d: явные `'a`, NLL-lite, linear File API.
- [x] M3e: NLL для сохранённых ссылок, File write.
- [x] M3f: borrow splitting по полям, file streaming.
- [x] M3g: NLL в циклах/копиях/лямбдах, вложенный splitting, write в позицию.
- [x] M3h: динамические индексы/строки, linear-циклы и `return`, append/truncate.
- [x] M4a: core IR, Cranelift, syscall-рантайм, ELF-линкер, hello/arith.
- [x] M4b.1: `println(Bool)`, раздельные RX/RW-сегменты.
- [x] M4b.2a: bump-аллокатор, `Str`-значения, concat/len/eq, dynamic println.
- [x] M4b.2b: списки `[Int]`/`[Bool]`/`[Str]`, индексация, `len`, `for`.
- [x] M4b.2c: закрытые записи, layout полей, доступ/передача/возврат.
- [x] M4b.2d: мономорфные ADT, конструкторы, `match`, guards.
- [x] M4b.2e: аргументы `main`, `panic`, нативные ADT/string примеры.
- [x] M4c.1: section headers, `exit(code)`, native exit-код.
- [x] M4c.2a: `pl build --release`, Cranelift opt_level=speed.
- [x] M4c.2b: ARM64 ELF, AArch64 runtime-заглушки, qemu-тест.
- [x] M4: acceptance достигнут на x86-64 и ARM64.
- [x] M4-polish/DWARF: line info для native (M10c).
- [x] M5: логика с cut, typed solutions и таблизацией.
- [x] M6a: `spawn`/`await`, `async fn`, пул воркеров, `--threads N`, sleep.
- [x] M6b: `Chan[T]`/`send`/`recv` между задачами.
- [x] M6-polish: work-stealing, `Mutex`/`RwLock`/`Shared`, TCP echo-сервер.
- [x] M6-runtime-polish: nonblocking TCP и отмена задач (M10b).
- [x] M10b/M10f.8: nonblocking TCP, epoll-wait и отмена blocking TCP.
- [x] M6-runtime-polish: параллельный native async, blocking pool, native TCP epoll-wait.
- [x] M7: fs/bytes/ELF/text/fmt stdlib, калькулятор и безопасный ELF-патчер.
- [x] M8: release-polish — symtab, backtrace, диагностики, `pl --version`.
- [x] M9: native backtrace через shadow stack, source-имена кадров.
- [x] M10a: модульная видимость функций, типов, типажей и вариантов (`mod`/`use`/`pub`).
- [x] M10b: отмена задач, nonblocking TCP.
- [x] M10c: DWARF v4 line info для native.
- [x] M10d: видимость функций, типов, типажей и вариантов завершена.
- [x] M10e: native Char/UTF-8 и Str-интерполяция.
- [x] M10f.1: native Int-интерполяция.
- [x] M10f.2: native Bool/Char-интерполяция.
- [x] M10f.3: native nested ADT/records.
- [x] M10f.4: native Float, Float-контейнеры и Float-интерполяция.
- [x] M10f.5: native format specs (`x`/`X`/`b`/`o`, zero-padding).
- [x] M10f.6: native Bytes, печать/интерполяция и контейнеры.
- [x] M10f.7: native fs (`read_file*`/`write_file*`/`file_exists`).
- [x] M10f.8: epoll-wait и отмена blocking TCP.
- [x] M10f.9: envp/auxv, статический TLS и фатальные сигналы.
- [x] M10f.10: стратификация таблиц и отложенная негация.
- [x] M10f.11: native последовательный async, sleep/cancel, assert/fmt.
- [x] M10f.12: native text builtins (`trim`/`starts_with`/`ends_with`/`parse_int`).
- [x] M10f.13: постоянный epoll reactor с eventfd.
- [x] M10f.14: SLG-подобная дельта-таблицация со стратификацией.
- [x] M10f.15: native endian-операции и ELF magic.
- [x] M10f.16: native ELF-секции (`elf_section_*`).
- [x] M10f.17: native text remainder (`slice`/`replace`/`parse_float`/`fmt_fixed`/`split*`).
- [x] M10f.18: native logic (`solve` → `[record]`).
- [x] M10f.19: параллельный native async (`spawn`/`async fn`/`await`/`cancel`).
- [x] M10f.20: blocking pool и отмена блокирующего fs.
- [x] M10f.21: SLG-подобные suspension/resume тесты.
- [x] M10f завершён.

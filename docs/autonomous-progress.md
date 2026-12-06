# Autonomous progress log

Формат: время — коммит — что сделано — что это дало — следующий шаг.
Работа ведётся локальными коммитами; каждый блок можно откатить отдельно.

## 2026-12-06

### 20:00–20:20 — CLI `skn`, язык Skein, `.kn`
- Язык: Skein; CLI: `skn` (алиасы `skein`, `pl`); исходники: `.kn`.
- `pl-cli` bin → `skn`; man `skn.1`; install/package symlink'и.
- Примеры переименованы `.pl` → `.kn`; docs/README команды → `skn`.
- Release tar: `skein-...`; GPG: `SKEIN_GPG_KEY`.
- Дало: 313 тестов, verify.sh ok, все примеры native x86-64/ARM64.

### 19:20–19:28 — Termux/ARM64 host-default target
- `pl build` без `--target` выбирает архитектуру хоста.
- `docs/release.md`: Termux-инструкция (кросс-компиляция и сборка
  компилятора на телефоне).
- Проверено: ARM64 ELF с x86-64 хоста работает на Termux.
- Тесты: 313, без изменений.

### 19:04–19:20 — hexdump без хардкода: file/stdin
- `examples/hexdump.kn`: аргумент = файл, нет аргумента = stdin.
- Добавлен `read_stdin_bytes() -> Bytes`: интерпретатор и native
  stub `pl_read_stdin` (x86-64/ARM64, рост буфера).
- `verify.sh`: примеры с `/dev/null`, release/native smoke для
  stdin и file.
- Дало: 313 тестов, clippy/fmt чисто, все примеры native x86-64/ARM64.

### 18:36–18:52 — hexdump-пример
- `examples/hexdump.kn`: offset, 16 байт hex, группы по 8, ASCII,
  padding; демо-файл без аргументов или указанный файл с аргументом.
- Работает interp + native x86-64/ARM64; тест
  `runs_native_hexdump_example`.
- Дало: 312 тестов, clippy/fmt чисто, все примеры native x86-64/ARM64.

### 18:13–18:36 — base64-пример, `clone` и borrow-builtins
- `examples/base64.kn`: encoder/decoder + round-trip; interp и native
  x86-64/ARM64 дают одинаковый вывод.
- Native-фиксы: owned-return через `if`/рекурсию, borrowed-view
  boxed-локалей, `bytes_to_str` теперь копирует Bytes.
- `clone(x)` builtin; `len`/`str`/`print`/`println`/`type_of`/
  `assert_eq` и сравнения заимствуют аргументы.
- Дало: 311 тестов, clippy/fmt чисто, все примеры native x86-64/ARM64.

### 15:27–15:47 — остатки лимитов: SLG, diagnostics, lambdas, release
- Top-down SLG для позитивных страт: per-relation таблицы, suspension
  продолжений, resumption на каждом новом ответе; cut/not — fallback.
- Multi-error внутри одной функции по statement-уровню.
- `@send`/`@sync` на generic-типах — условный маркерный impl.
- Native non-capturing lambdas через лифтинг в синтетическую функцию;
  capturing lambdas — явная диагностика.
- Release: man-страница `pl.1`, установка в `share/man/man1`,
  опциональная GPG-подпись.
- Дало: 307 тестов, clippy/fmt чисто, примеры native x86-64/ARM64.

### 15:00–15:27 — `@send`/`@sync`, function-типы, namespaces
- `@send`/`@sync` на функциях/методах и не-generic типах: проверка
  параметров/возврата/полей и маркерный impl.
- Function-типы `fn(T) -> R`: parser, type checker, интерпретатор;
  native `FuncAddr`/`CallIndirect` — именованные функции можно
  передавать/возвращать/вызывать косвенно на x86-64 и ARM64.
- Namespaces: `use m::{a, b}`, `use m::f as g`, вложенные модули,
  qualified-имена; алиасы работают в interp и IR.
- Native lambdas/closures как first-class значения — ограничение.
- Дало: 302 теста, clippy/fmt чисто, примеры native x86-64/ARM64.
- Все пять пунктов закрыты.

### 14:51–15:00 — multi-error diagnostics и коды ошибок
- `pl-types::check_all` + `CheckReport`: ошибки независимых функций
  собираются, а не обрывают проверку на первой.
- `pl-parser::parse_source_all`: восстановление на следующем
  top-level объявлении, несколько `PL0002`.
- Коды: `PL0001` lex, `PL0002` parse, `PL0100` type, `PL0101`
  unknown type/name, `PL0103` move/borrow, `PL0200` runtime,
  `PL0300` IR, `PL0301` native codegen.
- `pl check`/`pl build`/`pl run --check` печатают все ошибки;
  `pl parse` — частичный AST и все ошибки.
- Дало: 294 теста, clippy/fmt чисто, примеры native x86-64/ARM64.
- Следующее: language polish (`@send`/`@sync`, function-типы,
  namespaces) — закрыто следующим блоком.

### 14:42–14:51 — SLG answer restraint и suspension/resumption
- `add_rows` немедленно удаляет строки, покрытые новой более общей
  answer-строкой (incremental restraint).
- Unit-тесты: restraint, вложенная list-subsumption; interp-тест
  трёхзвенного цикла `a -> b -> c -> a` с base-фактами.
- Таблицация: SCC-level suspension/resumption (частичные таблицы +
  delta-возобновление); полный top-down per-call SLG не заявляется.
- Дало: 291 тест, clippy/fmt чисто, примеры native x86-64/ARM64.
- Следующее: diagnostics (multi-error и коды ошибок).

### 14:07–14:42 — allocator magazine/coalescing и общий epoll reactor
- Process heap: per-task magazine (16 bins × 4) для блоков ≤256 B;
  address-ordered free-list с two-sided coalescing, top-rewind и
  flush magazine при free верхнего блока.
- Shared arena: sorted free-list, coalescing и top-rewind.
- Native TCP: один epoll-fd на процесс, cached registration
  (MOD → DEL+ADD), eventfd для `cancel`; 1 s fallback timeout,
  5 ms только без eventfd.
- Тесты: `runs_native_allocator_reuse`, два TCP-подключения,
  отмена TCP с клонированным listener.
- Дало: 289 тестов, clippy/fmt чисто, примеры native x86-64/ARM64.
- Следующее: true SLG restraint/suspension (пункт 3).

### 13:40–13:43 — mutable refs, borrowed pipelines, answer subsumption
- Mutable `&mut` в агрегатах/возвратах: валидные borrowed-алиасы
  (`[&mut x]`, `identity_mut`) работают; owned временная `&mut temp`
  в агрегате/возврате отвергается диагностикой вместо утечки.
- Borrowed-source pipelines: `map`/`where`/`head`/`last`/`reverse`/
  `take`/`drop`/`push`/`join` работают от полей-списков, не освобождая
  чужой контейнер; добавлены pipeline-стадии `take(2)`/`drop(1)`/
  `push(x)`/`join(sep)`.
- `pl-logic`: answer subsumption — новые строки, покрытые существующей
  более общей строкой, не добавляются; добавлен unit-тест
  `subsumption_prefers_general_answers`.
- Answer subsumption завершён compaction'ом: после fixpoint таблицы
  удаляют строки, покрытые более общей; добавлен unit-тест.
- Дало: 287 тестов, clippy чист, все примеры native x86-64/ARM64.
- Перечисленные остатки закрыты.

### 13:25–13:40 — owned Ref в агрегатах и возвратах
- Immutable `&T` в списках/записях/ADT deep-copy'ится в owned Ref-box;
  `deep_free` освобождает inner и box. Return immutable Ref возвращает
  owned-копию, caller помечает Call dst owned. Mutable Ref остаётся
  transfer/leak.
- Дало: 300k циклов `&temp` в списке/записи и `identity_ref` без OOM;
  тест `runs_native_ref_ownership` расширен.
- Осталось: mutable Ref в агрегатах/возвратах, answer
  subsumption/restraint, borrowed-source pipelines.

### 13:06–13:25 — logic non-ground answers, grammar и linker docs
- `pl-logic`: answer-таблицы хранят негрунтовые строки с канонизацией
  переменных и freshening при lookup; `add_rows` больше не отбрасывает
  non-ground ответы. Добавлен тест `query`/modules/non-ground answers
  в интерпретаторе и native logic.
- `docs/grammar.md` + golden AST `crates/pl-parser/tests/golden/` и
  разбор всех `examples/*.kn`.
- `docs/linker.md`: сегменты, символы, x86-64/AArch64 релокации,
  секции ELF и ограничения.
- M5-polish/грамматика/линкер отмечены закрытыми; остаётся answer
  subsumption/restraint и owned Ref в агрегатах/возвратах.
- Дало: 283 теста (с golden), clippy чист.

### 12:45–13:06 — owned temporary refs и fs-отмена
- `&temp` Ref-боксы получили владение: `owned_refs`/
  `owned_boxed_refs`/`claimed_refs`; Drop освобождает inner + box,
  alias не double-free, `&local` остаётся заимствованным.
- Временные owned refs, переданные в пользовательскую функцию,
  освобождаются после statement; Return передаёт владение.
- Native fs-отмена покрыта тестом: `read_file`/`write_file` на FIFO
  отменяются через SIGTERM после grace.
- Дало: 280 тестов, clippy чист, все примеры native x86-64/ARM64.
- Осталось: owned Ref внутри агрегатов/возвратов, borrowed-source
  pipeline edge cases, M5-polish/грамматика/линкер.

## 2026-12-05

### 19:18–21:51 — full native ownership
- Handles: `HandleWrap` с arena-обёртками, `deep_copy`/`deep_free`
  клонируют/освобождают refcount; пользовательские списки/записи/ADT
  клонируют handle-поля, контейнеры хранят arena-обёртки, getters
  клонируют в heap, `recv` передаёт владение.
- Spawn: все owned-memory captures deep-copy'ятся в child heap,
  очищаются на выходе; состояние parent восстанавливается после
  lowering child; task slots переиспользуются через free-list.
- Match: per-arm shallow-free контейнера, если источник не был
  «заclaim'лен» pattern-биндингом; field/index больше не перемещают
  базу; исправлены рекурсивные ADT (`sum`, calculator).
- List builtins: `map`/`where`/`take`/`drop`/`head`/`last`/`push`/
  `each`/`fold`/`sum`/`join` освобождают/клонируют элементы;
  `ListConcat`/`StrConcat` освобождают временные контейнеры/строки.
- Boxed locals (функции с refs) получили Drop: unbox → deep_free →
  free box, с `moved_boxed`; `&`-аргументы больше не боксятся зря,
  временные `&temp` освобождаются после statement/итерации.
- Дало: 278 тестов, clippy чист, все примеры native x86-64/ARM64.
- Осталось: Ref-боксы пользовательских `&temp`, fs-отмена и
  borrowed-source edge cases в pipeline.

### 19:14–19:18 — refcount возвращаемых handle
- `Return` для handle: если значение escape-илось (взято из агрегата/
  контейнера), возвращается refcount-клон обёртки; иначе владение
  передаётся. `Call dst` для не-async handle больше не escape-ится.
- Дало: 1M циклов `make()`/`identity()` с возвратом `Shared` без OOM
  на x86-64/ARM64; 277 тестов.
- Осталось: handle в агрегатах/`spawn` и временные значения read-only
  builtins.

### 18:55–19:14 — refcount handle-аргументов функций
- У блоков `Shared`/`Mutex`/`RwLock`/`Chan` появился атомарный
  refcount; `HandleClone`/`HandleUnref`, `pl_handle_clone`/
  `pl_handle_unref`.
- Аргументы пользовательских функций передаются как клоны обёрток с
  `+1` к refcount; параметры-хэндлы принадлежат каллеру/кале и
  освобождаются на выходе. `shared_get`/`mutex_get`/`recv`/агрегаты/
  `spawn` по-прежнему escape/leak.
- Дало: 1M циклов `shared`/`mutex`/`chan`, переданных в helper-функцию,
  без OOM на x86-64/ARM64; 277 тестов.
- Осталось: handle в агрегатах/возвратах/`spawn` и временные значения
  read-only builtins.

### 18:17–18:55 — native TCP epoll и кооперативная отмена
- `pl_tcp_wait`: `epoll_wait` с 5 ms timeout и проверкой per-task
  cancel-флага; используется в `tcp_accept`/`tcp_read`/`tcp_read_line`/
  `tcp_write`.
- `TaskSelf` + cancel-флаг в shared-арене на задачу; `pl_task_cancel`
  ставит флаг, ждёт до 20 ms, затем SIGTERM; `pl_task_release`
  освобождает флаг.
- Исправлены ARM `x30` при вложенных `bl`, сохранение индекса
  `tcp_read_line` и reload длины `tcp_write` через epoll-wait.
- Дало: native cancel блокирующего TCP без немедленного kill; 277
  тестов; x86-64/ARM64.
- Осталось: refcount для ушедших handle, copy-retaining элементы.

### 18:01–18:17 — консервативный Drop handle-типов
- `Shared`/`Mutex`/`RwLock`/`Chan`/TCP освобождаются, если handle не
  ушёл из функции; escape-пометки в `emit` для вызовов, агрегатов,
  `HandleNew/Set`, `ChanSend`, `FieldStore/StoreRef`, `Copy`,
  `FromRaw/ToRaw`, `FieldLoad/ListIndex`, `Await`.
- `deep_free` не трогает handle-поля; исправлен use-after-free при
  передаче Copy-handle в функцию, которая его не использует.
- Дало: 10M циклов `shared`+`shared_get`, 1M создания Mutex/Chan без
  OOM на x86-64/ARM64; 276 тестов.
- Осталось: handle, ушедшие в агрегат/функцию/задачу, живут до конца
  процесса (нужен refcount).

### 17:47–18:01 — shared arena free-list и copy-out
- Арена: 32-байтный заголовок (offset, chunk free-list, lock, small
  free-list); `pl_arena_alloc` first-fit/split, `pl_arena_free`
  top-rewind/merge.
- `ArenaFree`/`AllocHeap`/`HeapStrClone`/`deep_copy_to_heap`;
  shared_get/read/recv копируют в heap, set/write/recv/update
  освобождают старое arena-значение; временные heap-значения после
  shared-copy освобождаются.
- Дало: 1M циклов mutex/chan с `[[Int]]` без OOM на x86-64/ARM64.
- Осталось: immutable Shared-ячейки/handle-блоки и epoll.
### 17:38–17:47 — copy-retaining builtins shallow-free
- list-builtins (`map`/`where`/`fold`/`each`/`push`/`reverse`/`take`/
  `drop`/`head`/`last`/`sum`/`join`) освобождают контейнер-источник.
- Убран leak старого list-аккумулятора в `map`/`where` и `value_to_str`;
  `int`/`float`/`read_file`/`write_file`/`str_bytes` и Str/Bytes-операции
  возвращают владение.
- Дало: 200k циклов map/push/reverse без OOM; тест drop расширен.
- Осталось: shared-arena refcount/Drop и epoll-реактор.

### 17:17–17:38 — `08cf3ad` Native Drop and allocator free-list
- Per-process free-list (`pl_alloc` first-fit/split, `pl_free` top-rewind),
  автоматический Drop owned-локалей/параметров/биндингов, рекурсивное
  освобождение Str/Bytes/списков/записей/ADT, read-only builtins
  возвращают владение.
- Дало: 5M циклов с аллокациями, `len(s)`, `consume(s)`, `s + "c"`,
  `int(s)` без OOM.

### 16:37–17:17 — `15fb08d` Shared arena: chunk free-list and deep-copy
- Заголовок арены `[offset, free_list]`, task-чанки возвращаются и
  переиспользуются, deep-copy результатов/shared-агрегатов.
- Дало: 100 последовательных spawn/await, `Chan[[Int]]`, `Mutex[[Str]]`.

### 16:21–16:37 — `64c399f` Aggregate show/str, refs in aggregates, return-only generics
- `show`/`str` для списков/tuple/записей/ADT, `println` ADT,
  `ElemType::Ref`, вывод `T` из expected-типа.
- Дало: `show([1,2])`, `show(Some(3))`, `[&Int]`, `fn empty[T]() -> [T]`.

### 15:58–16:21 — `d8723fd` Native generics, traits, modules, open records, stack effects
- Мономорфизация generic-функций, trait-резолвинг, сбор из модулей,
  row-полиморфные записи, stack-effect пайплайны, печать tuple/списков.
- Дало: все `examples/*.kn` собираются и работают нативно.

### 15:32–15:58 — `9521d3c` Native references and borrowing
- `Type::Ref`, `BoxNew`/`LoadRef`/`StoreRef`, `&`/`&mut`/`*`,
  borrow splitting по полям/индексам/строкам, ref-параметры/возвраты.
- Дало: `borrow*.pl`, `nll.pl`, `return_ref.pl`, `elf_patch.pl` в native.

### 15:10–15:32 — `4b91502` Native polish
- `print`, вывод `T` для `chan()`, рекурсивные generic ADT, record-алиасы,
  безопасные list-паттерны, общий main-heap, Float без хвостовых нулей.
- Дало: native `calculator.pl`, `linear_record.pl`, `linear_loop.pl`.

### 15:05–15:10 — `0b7ac89` Native TCP, shared primitives, type_of
- TCP на raw syscalls, `Chan`/`Shared`/`Mutex`/`RwLock`, `type_of` shapes.
- Дало: `async_channel.pl`, `shared_state.pl`, TCP echo в native.

### 14:27–15:05 — `7a48326` Native nested lists and generic ADTs
- `[[T]]`, `Type::NestedList`, generic ADT monomorphization.
- Дало: матрицы, `Box[T]`/`Pair[A,B]`/`Maybe[T]` в native.

### 13:46–14:27 — `ad91339` Native file handles
- `open`/`create`/`read`/`write`/`append`/`read_line`/`read_bytes`/`seek`/`truncate`/`close`.
- Дало: потоковый fs-stdlib в native, roundtrip на x86-64/ARM64.

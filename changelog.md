# Changelog

Время указано локально (UTC+05). Записи добавляются по мере работы;
в каждой — что изменено и зачем.

## 2026-12-04 23:22–23:49 — M10a–d: модули, отмена, nonblocking TCP, DWARF

- **23:22–23:47 — модульная видимость функций, типов, типажей и вариантов.**
  `function_modules`, `qualified_functions`, `type_modules`,
  `qualified_types`, `variant_types`, `trait_modules`,
  `qualified_traits`, `module_imports`, `current_module`; `mod`/`use`/
  `pub` работают для функций, типов, вариантов и типажей; `pl run`
  по умолчанию type-check'ает (`--no-check` отключает). Зачем:
  private/pub раньше игнорировались. Дало: qualified functions/types,
  `use`/glob, видимость вариантов и trait bounds; private снаружи
  отвергается. Ограничение: методы типажей остаются глобальными.
- **23:26 — cooperative cancellation.** `TaskState` + `Arc<AtomicBool>`,
  builtin `cancel(task)`, проверки в `eval_block`/`while`/`for`/`sleep`.
  Зачем: задачи нельзя было остановить. Дало: busy-loop и долгий sleep
  отменяются; `cancel(t); await t` — use-after-move. Ограничение:
  blocking I/O не прерывается.
- **23:29 — nonblocking TCP.** `tcp_listener_nonblocking`,
  `tcp_stream_nonblocking`, `tcp_accept_opt`, `tcp_read_opt`;
  `WouldBlock` -> `None`. Зачем: блокирующий API не даёт event-loop.
  Дало: listener/stream опрашиваются без блокировки. Ограничение:
  это не epoll и не отмена read/write.
- **23:32 — DWARF v4.** `gimli`, `DebugFunction`, `.debug_info/
  .debug_abbrev/.debug_line/.debug_line_str/.debug_str`; `pl build`
  передаёт file/line/column. Зачем: shadow-stack backtrace не заменяет
  debug info. Дало: `readelf --debug-dump` и `addr2line` работают без
  предупреждений; разметка по началам функций.
- **23:50–23:54 — native Char.** `Type::Char`/`ElemType::Char`,
  Char-литералы в `match`, `[Char]`, UTF-8 `pl_println_char` на
  x86-64/ARM64. Зачем: native не поддерживал Char. Дало: Unicode-вывод
  и match/for по Char; `runs_native_char`. Ограничение: нет Char↔Str.
- **2026-12-06 20:00–20:20 — CLI `skn`, язык Skein, расширение `.kn`.**
  Язык официально называется **Skein**; CLI-бинарь — `skn`, алиасы
  `skein` и `pl`, исходники — `*.kn`, конфиги/манифесты — `*.skn`.
  `pl-cli` теперь собирает `skn`; man-страница `skn.1`; install/package
  ставят `skn` + symlink'и `skein`/`pl`; release-тарбол называется
  `skein-<version>-<target>.tar.gz`; GPG-переменная — `SKEIN_GPG_KEY`.
  Все примеры переименованы `*.pl` → `*.kn`; команды в README/release
  обновлены на `skn`. Дало: 313 тестов, clippy/fmt чисто, все примеры
  native x86-64/ARM64.
- **2026-12-06 19:20–19:28 — Termux/ARM64: host-default target и docs.**
  `pl build` без `--target` теперь выбирает архитектуру хоста
  (`aarch64` на Termux/ARM64, `x86_64` на x86-64). Добавлена
  Termux-инструкция в `docs/release.md`: кросс-компиляция программы с
  x86-64 и сборка самого компилятора на телефоне. Проверено: ARM64
  ELF, собранный на x86-64, запускается на Termux; `pl build` на
  x86-64 по умолчанию даёт x86-64.
- **2026-12-06 19:04–19:20 — hexdump без хардкода: file/stdin + `read_stdin_bytes`.**
  `examples/hexdump.kn` больше не создаёт демо-файл: с аргументом
  дампит файл, без аргументов читает stdin через новый builtin
  `read_stdin_bytes() -> Bytes` (интерпретатор + native x86-64/ARM64
  stub `pl_read_stdin`, рост буфера по мере чтения). `verify.sh`
  прогоняет примеры с `/dev/null` и smoke-тестирует stdin/file на
  release-бинаре. Дало: 313 тестов, clippy/fmt чисто, все примеры
  native x86-64/ARM64.
- **2026-12-06 18:36–18:52 — hexdump-пример.**
  Добавлен `examples/hexdump.kn`: offset `%08x`, 16 байт в hex с
  группами по 8, ASCII-колонка, padding; без аргументов создаёт
  демо-файл и печатает его дамп, с аргументом — дампит указанный файл.
  Работает в интерпретаторе и native x86-64/ARM64; добавлен тест
  `runs_native_hexdump_example`. `scripts/verify.sh` теперь собирает
  release-бинарь и smoke-тестирует его на `base64.pl`/`hexdump.pl`
  (x86-64 и ARM64). `pl --version` печатает короткий git-коммит и
  профиль (`debug`/`release`), чтобы устаревший бинарь был заметен. Дало: 312 тестов, clippy/fmt чисто, все примеры
  native x86-64/ARM64.
- **2026-12-06 18:13–18:36 — base64-пример, `clone` и borrow-семантика builtins.**
  Добавлен `examples/base64.kn` (encoder/decoder с round-trip на interp и
  native x86-64/ARM64). По ходу найдены и исправлены native-баги:
  возврат owned-значения через `if`/рекурсию освобождался при выходе
  функции; borrowed-view boxed-локалей ошибочно попадал в temp-free;
  `pl_bytes_to_str` возвращал view вместо копии, из-за чего `println`
  освобождал исходный `Bytes`. Добавлен builtin `clone(x)`, а `len`,
  `str`, `print`/`println`, `type_of`, `assert_eq` и сравнения теперь
  заимствуют аргументы, а не перемещают их; `clone`/сравнения и
  `bytes_to_str` сохраняют исходное значение живым. Дало: 311 тестов,
  clippy/fmt чисто, все примеры native x86-64/ARM64.
- **2026-12-06 15:27–15:47 — остатки лимитов: SLG, diagnostics, lambdas, release.**
  Таблицация позитивных страт переведена на top-down SLG с per-relation
  таблицами, приостановкой продолжений и возобновлением на каждом новом
  ответе; страты с cut/not остаются на SCC-фallback. Type checker теперь
  собирает несколько ошибок внутри одной функции по statement-уровню.
  `@send`/`@sync` на generic-типах дают условный маркерный impl (все
  параметры должны быть Send/Sync). Native получил non-capturing lambdas:
  лямбда лифтится в синтетическую функцию и вызывается через function
  pointer; capturing lambdas дают явную диагностику. Release: man-страница
  `docs/pl.1`, установка в `share/man/man1`, опциональная GPG-подпись
  `PL_GPG_KEY`. Дало: 307 тестов, clippy/fmt чисто, примеры native
  x86-64/ARM64.
- **2026-12-06 15:00–15:27 — `@send`/`@sync`, function-типы и namespaces.**
  `@send`/`@sync` разбираются для функций, методов и типов; type checker
  проверяет параметры/возврат функций и поля типов, для не-generic
  типов генерируется маркерный impl. Function-типы `fn(T, ...) -> R`
  разбираются, проверяются и работают в интерпретаторе; native получил
  `FuncAddr`/`CallIndirect`, поэтому именованные функции можно
  передавать, возвращать и вызывать косвенно на x86-64/ARM64.
  Namespaces: `use m::{a, b}`, `use m::f as g`, вложенные модули и
  qualified-имена; алиасы разрешаются в интерпретаторе и IR. Native
  lambdas/closures как first-class значения пока не поддержаны.
  Дало: 302 теста, clippy/fmt чисто, примеры native x86-64/ARM64.
- **2026-12-06 14:51–15:00 — multi-error diagnostics и коды ошибок.**
  `pl-types::check_all` собирает ошибки независимых функций в
  `CheckReport`, `pl-parser::parse_source_all` восстанавливается на
  следующем объявлении и возвращает несколько parse-ошибок. CLI
  печатает все ошибки с кодами: `PL0001` lex, `PL0002` parse,
  `PL0100` type, `PL0101` unknown type/name, `PL0103` move/borrow,
  `PL0200` runtime, `PL0300` IR lowering, `PL0301` native codegen.
  `pl check`/`pl build`/`pl run --check` используют multi-error путь;
  `pl parse` печатает частичный AST и все ошибки. Дало: 294 теста,
  clippy/fmt чисто, примеры native x86-64/ARM64.
- **2026-12-06 14:42–14:51 — SLG answer restraint и suspension/resumption.**
  `add_rows` теперь немедленно удаляет более специфичные answer-строки,
  когда приходит более общая (incremental restraint), а не только при
  финальной компакции. Добавлены unit-тесты на restraint и вложенную
  subsumption, а также interp-тест на трёхзвенный цикл
  `a -> b -> c -> a` с base-фактами: все три таблицы получают полный
  набор ответов. Документировано: таблизация использует SCC-level
  suspension/resumption (рекурсивные подцели видят частичные таблицы
  и возобновляются delta-итерациями); полный top-down per-call SLG не
  заявляется. Дало: 291 тест, clippy/fmt чисто, примеры native
  x86-64/ARM64.
- **2026-12-06 14:07–14:42 — allocator magazine/coalescing и общий epoll reactor.**
  Per-task magazine (16 size-class bins × 4 блока) для мелких
  выделений; process heap переведён на address-ordered free-list с
  two-sided coalescing, top-rewind и сбросом magazine при
  освобождении верхнего блока. Shared arena получила sorted free-list,
  coalescing и top-rewind. Native TCP использует один epoll-fd на
  процесс, cached registration (MOD с fallback DEL+ADD) и eventfd-
  пробуждение при `cancel`; без eventfd остаётся 5 ms polling, с ним —
  1 s fallback. Добавлены тесты `runs_native_allocator_reuse`,
  двух подключений в `runs_native_tcp` и отмены TCP с клонированным
  listener. Дало: 289 тестов, clippy/fmt чисто, все примеры native
  x86-64/ARM64. Зачем: убрать O(n) поиск, фрагментацию, epoll-create
  на каждый wait и 5 ms busy-poll при отмене.
- **2026-12-06 13:40–13:43 — mutable refs, borrowed pipelines, answer subsumption.**
  Валидные borrowed `&mut` в агрегатах/возвратах работают, owned
  временная `&mut temp` там же отвергается диагностикой. Pipeline-
  стадии `take`/`drop`/`push`/`join` и borrowed-списки из полей
  поддержаны для list-builtins. `pl-logic` не добавляет новую
  answer-строку, если её покрывает более общая существующая
  (answer subsumption); после fixpoint таблицы компактятся, удаляя
  строки, покрытые более общей. Дало: 287 тестов, все примеры native
  x86-64/ARM64. Перечисленные остатки закрыты.
- **2026-12-06 13:25–13:40 — owned Ref в агрегатах и возвратах.**
  Immutable `&T` в списках/записях/ADT deep-copy'ится в owned Ref-box,
  `deep_free` освобождает inner и box; Return immutable Ref возвращает
  owned-копию, caller помечает Call dst owned. Mutable Ref остаётся
  transfer/leak. Дало: 300k циклов `&temp` в агрегате и `identity_ref`
  без OOM; тест расширен.
- **2026-12-06 13:06–13:25 — logic non-ground answers, grammar и linker docs.**
  `pl-logic` хранит негрунтовые answer-строки с канонизацией переменных
  и freshening при lookup; добавлены тесты `query`/modules/non-ground
  answers. Созданы `docs/grammar.md` с golden AST и разбором всех
  примеров, `docs/linker.md` с сегментами/символами/релокациями.
  M5-polish, грамматика и линкер закрыты; остаётся answer
  subsumption/restraint. Дало: 283 теста.
- **2026-12-06 12:45–13:06 — owned temporary refs и fs-отмена.**
  `&temp` Ref-боксы получили владение (`owned_refs`/`owned_boxed_refs`/
  `claimed_refs`); Drop освобождает inner и box, alias не даёт
  double-free, `&local` остаётся заимствованным; временные owned refs
  в вызовах освобождаются после statement, Return передаёт владение.
  Добавлен native-тест отмены `read_file`/`write_file` на FIFO.
  Дало: 280 тестов, все примеры native x86-64/ARM64. Осталось:
  owned Ref в агрегатах/возвратах, borrowed-source pipelines, M5-polish,
  грамматика, линкер.
- **19:18–21:51 — full native ownership.** handle-обёртки вынесены в
  arena (`HandleWrap`), `deep_copy`/`deep_free` клонируют/освобождают
  refcount; пользовательские агрегаты клонируют handle-поля,
  контейнеры хранят arena-обёртки, getters клонируют в heap, `recv`
  передаёт владение. Spawn deep-copy'ит все owned-memory captures в
  child heap и очищает их; состояние parent восстанавливается;
  task slots переиспользуются. Match освобождает контейнер per-arm,
  field/index не перемещают базу. `map`/`where`/`take`/`drop`/`head`/
  `last`/`push`/`each`/`fold`/`sum`/`join` получили ownership
  элементов; `ListConcat`/`StrConcat` освобождают временные
  контейнеры/строки. Boxed locals получили Drop с `moved_boxed`,
  `&`-аргументы не боксятся зря, временные `&temp` освобождаются.
  Зачем: убрать остаточные утечки и double-free. Дало: 278 тестов,
  все примеры native x86-64/ARM64. Осталось: Ref-боксы `&temp`,
  fs-отмена, borrowed-source edge cases.
- **19:14–19:18 — refcount возвращаемых handle.** `Return` для
  handle клонирует обёртку/refcount, если значение взято из агрегата
  или контейнера, иначе передаёт владение; `Call dst` для не-async
  handle больше не escape-ится. Зачем: закрыть утечку handle,
  возвращаемых из функций. Дало: 1M циклов `make()`/`identity()` без
  OOM; 277 тестов. Ограничение: handle в агрегатах/`spawn` и
  временные значения read-only builtins.
- **18:55–19:14 — refcount handle-аргументов функций.** у
  `Shared`/`Mutex`/`RwLock`/`Chan`-блоков появился атомарный refcount
  (`HandleClone`/`HandleUnref`, `pl_handle_clone`/`pl_handle_unref`);
  аргументы пользовательских функций передаются клонами обёрток с
  `+1`, параметры освобождаются на выходе. Зачем: убрать утечку
  handle, передаваемых в helper-функции. Дало: 1M циклов
  `shared`/`mutex`/`chan` через функцию без OOM; 277 тестов.
  Ограничение: handle в агрегатах/возвратах/`spawn` и временные
  значения read-only builtins пока живут до конца процесса.
- **18:17–18:55 — native TCP epoll и кооперативная отмена.** добавлен
  `pl_tcp_wait` (`epoll_wait` 5 ms + per-task cancel-флаг) для
  `tcp_accept`/`tcp_read`/`tcp_read_line`/`tcp_write`; `TaskSelf`,
  cancel-флаг в shared-арене, `pl_task_cancel` ставит флаг, ждёт до
  20 ms, затем SIGTERM; `pl_task_release` освобождает флаг. Зачем:
  отменять блокирующий TCP кооперативно, не убивая задачу сразу.
  Дало: native cancel TCP accept/read, 277 тестов, x86-64/ARM64.
  Исправлены ARM `x30` при вложенных `bl`, индекс `tcp_read_line` и reload длины `tcp_write`.
- **18:01–18:17 — консервативный Drop handle-типов.** handle
  (`Shared`/`Mutex`/`RwLock`/`Chan`/TCP) освобождается, если не ушёл из
  функции; escape-пометки в `emit` для вызовов, агрегатов, `HandleNew/
  Set`, `ChanSend`, `FieldStore/StoreRef`, `Copy`, `FromRaw/ToRaw`,
  `FieldLoad/ListIndex`, `Await`; `deep_free` не трогает handle-поля.
  Зачем: убрать утечку shared-ячеек/handle-блоков в циклах и
  use-after-free при Copy-передаче handle. Дало: 10M циклов
  `shared`+`shared_get`, 1M циклов создания Mutex/Chan без OOM;
  alias/copy-семантика сохранена. Ограничение: ушедшие handle живут до
  конца процесса.
- **17:47–18:01 — shared arena free-list и copy-out.** арена получила
  small free-list/lock, `pl_arena_alloc` first-fit/split и
  `pl_arena_free` top-rewind/merge; `ArenaFree`/`AllocHeap`/
  `HeapStrClone`/`deep_copy_to_heap`; get/read/recv копируют значение в
  heap, set/write/recv/update освобождают старое arena-значение;
  временные heap-значения после shared-copy освобождаются. Зачем:
  убрать утечку shared-значений и временных списков. Дало: 1M циклов
  mutex/chan с `[[Int]]` без OOM.
- **17:38–17:47 — copy-retaining builtins shallow-free.** list-builtins
  (`map`/`where`/`fold`/`each`/`push`/`reverse`/`take`/`drop`/`head`/
  `last`/`sum`/`join`) освобождают контейнер-источник; убран leak
  list-аккумулятора в `map`/`where` и `value_to_str`; `int`/`float`/
  `read_file`/`write_file`/`str_bytes` и Str/Bytes-операции возвращают
  владение. Зачем: убрать утечку контейнеров. Дало: 200k циклов
  map/push/reverse без OOM.
- **17:17–17:38 — native Drop и allocator free-list.** per-process
  heap free-list (`pl_alloc` first-fit/split, `pl_free` top-rewind),
  автоматический Drop owned-локалей/параметров/pattern-биндингов,
  рекурсивное освобождение Str/Bytes/списков/записей/ADT; read-only
  builtins возвращают владение аргументу. Зачем: убрать bump-only
  исчерпание heap. Дало: 5M циклов с аллокациями, `len(s)`,
  `consume(s)`, `s + "c"`, `int(s)` без OOM; тест drop reclaims memory.
- **16:37–17:17 — shared arena free-list и deep-copy.** заголовок
  арены `[offset, free_list]`; heap-чанки задач возвращаются в free-list
  после await/cancel и переиспользуются; результаты задач и агрегаты для
  Shared/Mutex/RwLock/Chan deep-copy'ятся в арену; `TaskRelease`,
  `AllocShared`, `ArenaStrClone`, runtime `pl_task_release`/
  `pl_arena_clone_str`. Зачем: убрать лимит ~14 задач и утечку чанков.
  Дало: 100 последовательных spawn/await, `Chan[[Int]]`, `Mutex[[Str]]`;
  тест chunk reuse.
- **16:21–16:37 — native show/str агрегатов и мелкие детали.**
  `show`/`str` для списков/tuple/записей/ADT, `println` ADT, display-
  order записей, `show` для File/Task/handle-типов, ссылки в списках и
  записях (`ElemType::Ref`), вывод type-параметра из expected-типа для
  return-only generic. Зачем: закрыть мелкие расхождения. Дало:
  `show([1,2])`, `show(Some(3))`, `[&Int]`, `fn empty[T]() -> [T]`.
- **15:58–16:21 — native generics/traits/modules/rows/stack effects.**
  мономорфизация generic-функций, builtin `add`/`sub`/`mul`/`div`/
  `compare`, trait-резолвинг с impl'ами/default/generic impl, сбор
  функций/типов/трейтов из модулей, row-полиморфные открытые записи,
  stack-effect пайплайны, `println`/`print` для tuple/записей/списков.
  Зачем: закрыть последние крупные языковые блоки. Дало: все
  `examples/*.kn` собираются и работают нативно на x86-64/ARM64.
- **15:32–15:58 — native references/borrowing.** `Type::Ref`,
  `BoxNew`/`LoadRef`/`StoreRef`, упаковка локалей в ref-функциях;
  `&`/`&mut`/`*`, присваивание через ссылки, borrow splitting по полям,
  индексам списков/tuple и строкам; ref-параметры/возвраты; deref
  ref-аргументов builtins; `eq` для Bytes/Str; `text[i]` → `Char`.
  Зачем: закрыть крупный блок ссылок. Дало: native `borrow*.pl`,
  `nll.pl`, `return_ref.pl`, `elf_patch.pl` на x86-64/ARM64.
- **15:10–15:32 — native polish.** `print`; вывод `T` для `chan()` из
  `send`/`recv`; рекурсивные generic ADT через placeholder-layout;
  record-алиасы (`linear type Ticket = %{...}`); совместимость
  `[T]`/`NestedList`; безопасные list-паттерны; общий main-heap в
  mmap-арене (значения родителя видны детям) и копирование Str/Bytes в
  shared-арену; Float-вывод без хвостовых нулей; `type_of` для TCP.
  Зачем: закрыть мелкие расхождения. Дало: native `calculator.pl`,
  `linear_record.pl`, `linear_loop.pl`; тесты print/recursive generics/
  chan inference/list patterns/shared strings.
- **15:05–15:10 — native TCP, shared primitives, type_of.** TCP на raw
  syscalls (listen/accept/read/read_line/write/local_addr/close/nonblocking/
  accept_opt/read_opt) на x86-64/ARM64; `Chan`/`Shared`/`Mutex`/`RwLock`
  через handle-ADT и общую mmap-арену; `type_of` для List/Tuple/Record/
  Variant; Task-структуры в per-process слотах (фикс flaky nested spawn).
  Зачем: сеть и разделяемое состояние. Дало: `async_channel.pl` и
  `shared_state.pl` нативно; тесты `runs_native_tcp`,
  `runs_native_shared_primitives`, `runs_native_type_of_shapes`.
- **14:27–15:05 — native nested lists и generic ADTs.** `[[T]]` через
  `ElemType::List`/`Type::NestedList` (литералы, индексы, `len`, `for`,
  сигнатуры); мономорфизация `Box[T]`/`Pair[A,B]`/`Maybe[T]` с выводом
  type-аргументов из конструкторов и expected-типа. Зачем: матрицы и
  пользовательские generic-типы. Дало: вложенные списки и generic ADT на
  x86-64/ARM64; тесты `runs_native_nested_lists`,
  `runs_native_generic_adts`.
- **13:46–14:27 — native file handles.** `File`-layout, `open`/`create`/
  `read`/`write`/`append`/`read_line`/`read_bytes`/`seek`/`truncate`/
  `close`; `FieldStore`/`StrFind` и `pl_str_find`. Зачем: потоковый
  fs-stdlib. Дало: cursor-чтение/запись, совпадает с интерпретатором;
  тест `runs_native_file_handles`.
- **13:00–13:46 — native parity: stdlib, pipelines, Option/Result, tuples.**
  list-хелперы, преобразования, `chars`/`join`; пайплайны с inline
  лямбдами (`each`/`map`/`where`/`fold`), секции и `\name`;
  `Option`/`Result` с `?`; tuple-выражения/индексы/паттерны. Зачем:
  закрыть основной разрыв native/интерпретатор. Дало: пайплайны,
  `Some`/`Ok`/`Err`, tuple-match на x86-64/ARM64; тест
  `runs_native_stdlib_pipelines_option_and_tuples`.
- **12:05–12:53 — остаточные ограничения.** non-ground `not` как NAF;
  структурированный `spawn` (список/запись/ADT) теперь параллелен через
  глобальную shared mmap-арену 64 MiB (чанки 4 MiB, вложенный spawn
  работает); `slice` проверяет UTF-8 boundaries;
  `trim`/`split_whitespace` понимают Unicode whitespace; `split("")`/
  `replace("", ...)` совпадают с Rust. Зачем: убрать реальные хвосты
  M10f. Дало: тесты `runs_logic_non_ground_negation`,
  `runs_native_structured_spawn`, `runs_native_unicode_text`.
- **11:53–12:05 — native logic, параллельный async, blocking pool.**
  `pl-logic` вынесен в отдельный crate; native `solve` строит реальные
  `[record]`; `spawn`/`async fn` через pipe2+fork/clone, `await` читает
  сериализованный результат, `cancel` убивает процесс; fs-вызовы
  интерпретатора ушли в blocking pool с отменой. Зачем: закрыть
  оставшиеся крупные пункты M10f. Дало: native ancestor-запросы,
  параллельные sleep-задачи (<350 мс), отмена FIFO-read; тесты
  `runs_native_logic_solve`, `runs_native_parallel_spawn`,
  `cancels_blocking_file_read`, `runs_logic_suspension_resume`.
- **11:37–11:53 — native ELF-секции и остаток text.** настоящий
  ELF64-разбор `.shstrtab`/секций (`elf_section_*`); `slice`, `replace`,
  `parse_float`, `fmt_fixed`, `split`, `split_whitespace` с настоящими
  `[Str]`. Зачем: закрыть native ELF и text stdlib. Дало: `.text`
  offset/size/addr на реальном ELF, `fmt_fixed(2.567,2) == "2.57"`,
  split/split_whitespace на x86-64/ARM64; тесты
  `runs_native_elf_sections`, `runs_native_text_remainder`. Исправлены
  пустая строка `""` и регистры экспоненты в `parse_float`.
- **01:04–01:06 — native endian и ELF magic.** `read_u32_le`/
  `read_u64_le`/`write_u32_le`/`write_u64_le` с проверкой границ и
  `elf_is_valid` (magic); заглушки x86-64/ARM64. Зачем: бинарный stdlib.
  Дало: endian-roundtrip и ELF-проверка; тест
  `runs_native_endian_and_elf_magic`. Ограничение: секции ELF и
  heap 16 MiB.
- **01:00–01:04 — SLG-подобная дельта-таблицация.** после базовых
  ответов каждый stratum хранит seen-границу, новые строки — delta;
  каждая положительная tabled-цель по очереди выбирается как
  delta-вхождение. Зачем: убрать повторный полный перебор. Дало: тот же
  least fixpoint для ancestor/path/unreach и двойной рекурсии; тест
  `runs_logic_double_recursive_tabling`. Ограничение: без suspension
  негрунтовых подцелей.
- **00:58–01:00 — постоянный epoll reactor и eventfd-отмена.**
  `Reactor` с одним epoll-fd на Executor, `CancelHandle` с eventfd;
  `cancel` будит `tcp_accept`/`tcp_read` сразу, а не через 50 мс.
  Зачем: настоящий reactor и быстрая отмена. Дало: тест
  `cancels_blocking_tcp_accept` (<2 с). Ограничение: blocking pool нет.
- **00:51–00:58 — стратификация таблиц, native async и text.**
  негативные зависимости table-отношений разносят по stratum'ам,
  негативный цикл отвергается; native `spawn`/`await`/`async fn`
  выполняются последовательно, `sleep` через nanosleep, `cancel`
  no-op; `assert`/`assert_eq`, `fmt_hex`/`fmt_bin`, `starts_with`/
  `ends_with`/`trim`/`parse_int`. `gen_offsets.py` пересобирает оба
  `.bin`. Зачем: корректный `not` по таблицам и покрытие stdlib-примеров.
  Дало: стратифицированный reach/unreach и native-версии на
  x86-64/ARM64; тесты `runs_logic_stratified_negation`,
  `runs_native_async_sequential_and_assert`, `runs_native_text_builtins`.
- **00:39–00:51 — envp/auxv, TLS и сигналы.** `_start` сохраняет
  ENVP/AUXV, ставит статический TLS и sigaltstack, вешает обработчики
  SIGILL/SIGBUS/SIGFPE/SIGSEGV; builtins `os_env`/`os_raise`;
  `gen_offsets.py` генерирует `offsets.rs` (символы + rel32/bl
  `__pl_entry`) вместо ручных констант. Зачем: окружение, TLS и
  диагностируемые фатальные сигналы. Дало: `os_env("PATH")`,
  `os_raise(11)` → `fatal signal`, exit 139 на x86-64/ARM64.
- **00:34–00:39 — native fs и epoll-отмена TCP.** native
  `read_file`/`read_file_bytes`/`write_file`/`write_file_bytes`/
  `file_exists` на open/openat, lseek, read/write; epoll-wait для
  blocking `tcp_accept`/`tcp_read`/`tcp_read_line`/`tcp_write` с
  проверкой `cancel` каждые 50 мс. Зачем: native stdlib fs и
  прерываемая блокирующая сеть. Дало: файловый roundtrip и отмена
  TCP-ожиданий на x86-64/ARM64; тесты `runs_native_file_io`,
  `epoll_reactor_*`. Ограничение: epoll на каждый wait, без
  постоянного reactor-loop/eventfd; fs не прерывается.
- **00:21–00:34 — native format specs и Bytes.** `{n:08x}`/`{n:X}`/
  `{n:08b}`/`{n:o}`/`{neg:08}`, `IntToStrFmt` и `pl_int_fmt`; Bytes как
  полноценный native-тип: литералы, `bytes_len/get/slice/concat/patch`,
  `bytes_to_str`, `str_bytes`, сравнение, печать и интерполяция
  `b"..."`, Bytes в списках/записях/ADT. Зачем: последние базовые типы
  и hex-вывод. Дало: CRC-подобные строки и бинарные данные на
  x86-64/ARM64; `runs_native_format_specs`, `runs_native_bytes`.
  Ограничение: native fs (`read_file*`/`write_file*`) ещё нет.
- **00:11–00:20 — native Float.** f64-арифметика/сравнения,
  `pl_println_float` (6 знаков), Float в списках/записях/ADT,
  `pl_float_to_str` для интерполяции. Зачем: native не поддерживал
  Float. Дало: вычисления и вывод на x86-64/ARM64;
  `runs_native_float_and_containers`. Ограничение: 6 знаков, без
  format specs/NaN/Inf.
- **00:07–00:10 — native nested ADT/records.** `ElemType::Adt`/`Record`,
  вложенные конструкторы/поля, списки ADT; x86-64/ARM64. Зачем: native
  был ограничен скалярными полями. Дало: вложенные ADT и записи;
  `runs_native_nested_adt_and_records`.
- **00:05–00:06 — native Bool/Char-интерполяция.** `pl_bool_to_str`,
  `pl_char_to_str`, `BoolToStr`/`CharToStr`; `{flag}`/`{ch}` (UTF-8).
  Зачем: базовые типы в логах. Дало: `true/false` и `é` на x86-64/ARM64.
- **00:02–00:04 — native Int-интерполяция.** `pl_int_to_str`,
  `IntToStr`; `{n}` для Int на x86-64/ARM64. Зачем: Int — частый
  случай. Дало: `n = 42, neg = -7`; `runs_native_int_interpolation`.
  На этом шаге Float/format specs ещё отвергались.
- **23:55–23:56 — native Str-интерполяция.** `{{`/`}}`, `{name}` для
  Str-переменных, `StrConcat`, диагностика для format spec/не-Str.
  Зачем: native раньше печатал `{x}` литералом. Дало: `hello, {name}!`
  без Int/Float; `runs_native_str_interpolation`.
- **23:35–19:18 — проверка.** 277 тестов, clippy чист, все примеры,
  native x86-64/ARM64, DWARF проверен `readelf`/`addr2line`.
- M10d: видимость функций/типов/типажей/вариантов завершена.
- M10e: native Char/UTF-8 и Str-интерполяция (готово).
- M10f: native async/stdlib/логика, постоянный epoll loop, envp/TLS, SLG.

**Зачем:** M10 закрывает три крупных слоя: namespaces/visibility,
управление задачами и nonblocking I/O, стандартный debug info.
Разделение на M10a–d сохраняет проверяемые инкременты.

## 2026-12-04 22:43–23:00 — аудит ограничений и точечные фиксы

- **22:44:** интерпретатор терял stdout при `exit`/`panic`. `RuntimeError`
  хранит `output`, CLI печатает его до диагностики.
- **22:46:** `query` был только в лексере; парсер теперь принимает его
  как алиас `solve`; `logic_features.pl` использует `query`.
- **22:47:** native shadow stack расширен с 512 до 4096 кадров.
- **22:48:** калькулятор получил унарный минус (`Neg` в AST/eval).
- **22:50:** native `div`/`mod` по нулю теперь вызывает PL-панику,
  а не SIGFPE.
- **22:52:** native list-паттерны и `..rest` через `ListSlice` +
  `pl_list_slice`; рекурсивный `sum` работает на x86-64/ARM64.
- **22:53:** native or-паттерны разворачиваются в ветви; type checker
  требует одинаковых привязок в обеих ветвях.
- **22:55:** пустые списки с известным типом (`let xs: [Int] = []`,
  аргумент функции) lowering'ятся в native.
- **23:05:** `fn empty() -> [Int] { [] }` — return-тип теперь задаёт
  ожидаемый тип tail-выражения (`lower_block_expected`).
- **23:06:** type checker проверяет имена/Show в строковой интерполяции
  и подсказывает ближайшее имя; ошибки больше не ждут runtime.
- **23:08:** после tail-проверки обнаружен регресс `fn f() -> Int { panic() }`;
  `expr_diverges` разрешает `panic`/`exit` в non-Unit функции.
- **23:09:** `pl run` разбирает `--check`/`--threads` в любом порядке
  до аргументов программы.
- **22:56:** native add/sub/mul проверяются на overflow, div/mod — на
  ноль, сдвиги — на диапазон; парсер принимает `<<`/`>>`.
- **22:58:** native-интерполяция строк больше не печатает `{x}` молча —
  выдаётся явная диагностика.
- **22:58:** добавлен `pl run --check` для type-check перед запуском.
- **22:59:** `RuntimeError::early_return` упакован в `Box<Value>`,
  чтобы вернуть clippy `result_large_err` в норму.
- **23:03:** найден и исправлен OOB в native list-паттернах: safe-индекс
  `ListIndexSafe`/`pl_list_get_safe` не выходит на коротком списке,
  а отдаёт fallback-ветви.
- **23:00:** аудит зафиксирован в `docs/limitations-audit.md`.
- 217 тестов; крупные M10-пункты (modules/native async/DWARF/epoll)
  перечислены отдельно.

**Зачем:** пройти по всем заявленным ограничениям, закрыть локальные
дефекты и отделить реальные баги от крупных roadmap-фич, чтобы не
выдавать первые за вторые.

## 2026-12-04 22:26 — M9: native backtrace через shadow stack

- Runtime получил `TRACE_DEPTH`/`TRACE_STACK` (512 кадров) и заглушки
  `pl_trace_enter(Str*)`/`pl_trace_leave()` для x86-64 и ARM64.
- Codegen вставляет `pl_trace_enter` в пролог каждой PL-функции и
  `pl_trace_leave` перед каждым `return`; panic-заглушка печатает
  имена из shadow stack.
- `pl build` передаёт `trace_names` вида `inner (file.pl:1:1)`, поэтому
  native panic показывает не только функцию, но и источник.
- `pl_codegen::Options::trace_names` — опциональные human-readable
  имена; без них печатаются имена функций.
- Проверено на x86-64 и ARM64/qemu; panic-backtrace печатает
  `inner`/`middle`/`main` в правильном порядке.
- 206 тестов на момент M9.

**Зачем:** закрыть native-debug часть M9 без DWARF: shadow stack даёт
точный call stack в момент `panic`, а source-имена — привязку к файлу
и строке. DWARF/line tables, native async/stdlib, модули и epoll
требуют отдельных слоёв и вынесены в M10.

## 2026-12-04 22:08 — M8: release polish, backtrace и ELF-символы

- **ELF-символы:** линкер добавляет `.symtab`/`.strtab`; функции
  помечаются `GLOBAL|FUNC`, данные — `GLOBAL|OBJECT`. `nm` и
  `readelf -s` видят `main` и `__pl_entry`; section headers получили
  `sh_link`/`sh_info`/`sh_entsize`.
- **Backtrace интерпретатора:** `RuntimeError` хранит
  `TraceFrame { function, span }`, `call_user` добавляет кадр при
  раскрутке ошибки; `pl run` печатает `call stack:` с
  `file:line:column`.
- **Диагностики:** подсветка полного span (`^^^^`), корректный gutter,
  раскрытие табов и visual column; подсказки ближайших имён/типов через
  edit distance (`pritnln` -> `println`, `Innt` -> `Int`).
- **CLI:** `pl --version` / `pl version`, `docs/release.md` с
  release-checklist 0.1.
- 202 теста; README/design/release обновлены.

**Зачем:** закрыть release-polish M8: нативные бинарники теперь
инспектируются стандартными `nm`/`readelf`, ошибки интерпретатора
показывают стек, а диагностики стали пригодны для повседневной работы.
DWARF/line tables, нативный backtrace, native async и модульная
видимость требуют отдельного debug/runtime-слоя и вынесены в M9.

## 2026-12-04 21:51 — M7: stdlib, калькулятор и ELF-патчер

- **fs:** `read_file`/`write_file`/`read_file_bytes`/`write_file_bytes`/
  `file_exists`.
- **bytes:** аффинный `Bytes`, `bytes_len`/`bytes_get`/`bytes_slice`/
  `bytes_concat`/`bytes_patch`/`bytes_to_str`/`str_bytes`,
  `read_u32_le`/`write_u32_le`/`read_u64_le`/`write_u64_le`.
- **elf:** `elf_is_valid`/`elf_section_exists`/`elf_section_offset`/
  `elf_section_size`/`elf_section_addr`; только ELF64 little-endian,
  все границы проверяются с checked-арифметикой.
- **text:** `chars`/`trim`/`split`/`split_whitespace`/`starts_with`/
  `ends_with`/`replace`/`slice`/`parse_int`/`parse_float`.
- **fmt:** `fmt_hex`/`fmt_bin`/`fmt_fixed`.
- Read-only stdlib-параметры стали `&Str`/`&Bytes`; type checker разрешает
  временные ссылки на литералы и результаты вызовов.
- Демо `examples/calculator.kn` (токенизатор + рекурсивный спуск)
  и `examples/elf_patch.kn` (патч копии секции, исходник не меняется).
- `pl run` выполняет интерпретатор в потоке со стеком 128 MiB, воркеры —
  32 MiB; глубокая рекурсия теперь упирается в `MAX_CALL_DEPTH = 512`,
  а не в segfault. Это важно для рекурсивного калькулятора.
- 197 тестов, включая CLI-тесты `--threads` и запуск калькулятора;
  README/design обновлены.

**Зачем:** закрыть M7 практической stdlib и двумя acceptance-демо.
Stdlib пока встроенный (интерпретатор), без модулей `pl-std`; native
lowering fs/bytes/ELF/text/async остаётся на M8.

## 2026-12-04 21:26 — M6-polish: work-stealing, shared state, TCP

- Пул воркеров переведён на per-worker deque + injector + stealing.
- Добавлены `Mutex[T]`, `RwLock[T]`, `Shared[T]`:
  `mutex`/`mutex_get`/`mutex_set`/`mutex_update`, `rwlock`/`rw_read`/
  `rw_write`, `shared`/`shared_get`; handle Copy/Send.
- Минимальный TCP API на std::net: `tcp_listen`/`tcp_accept`/`tcp_read`/
  `tcp_read_line`/`tcp_write`/`tcp_close`/`tcp_local_addr`.
- Echo-сервер проверен тестом с реальным TCP-клиентом.
- Type checker: типы Mutex/RwLock/Shared/TcpListener/TcpStream,
  Copy-хендлы, Send-проверки.
- 189 тестов; примеры `shared_state.pl`, `network/echo_server.pl`.

**Зачем:** закрыть практический M6-polish: параллельное разделяемое
состояние и сетевой echo. Остались только необязательные
stackless-корутины с миграцией внутри await, epoll/nonblocking,
отмена задач и native async.

## 2026-12-04 20:59 — M6a/M6b: задачи, воркеры и каналы

- `spawn` запускает блок в пуле воркеров; `await` потребляет линейный
  `Task[T]` и возвращает результат, склеивая вывод задачи.
- `async fn` возвращает `Task[T]`; вызов ставит задачу в пул.
- `pl run --threads N` управляет числом воркеров (по умолчанию —
  available_parallelism); `sleep(ms)` — таймер.
- `Chan[T]`/`chan`/`send`/`recv`: каналы можно захватывать задачами,
  сообщения передаются через SendValue.
- Type checker: Send-проверки результата и захваченных refs, линейность
  Task, типы `Task[T]`/`Chan[T]`.
- 186 тестов; примеры `async_tasks.pl`, `async_parallel.pl`,
  `async_channel.pl`.

**Зачем:** закрыть практическую часть M6: таймер, параллельные CPU-задачи
и обмен сообщениями. Work-stealing, Mutex/RwLock/Shared, epoll-реактор
и echo-сервер требуют отдельного рантайма/сети и вынесены в M6-polish
и M7.

## 2026-12-04 20:38 — M5: логика, cut, таблизация

- AST/парсер: `rel`/`fact`/`table`, `solve`, `and`/`or`/`not`/`!`,
  `?var`, `is`; термы-атомы/числа/строки/списки/записи.
- Runtime-движок: унификация с occurs check, DFS, cut, negation-as-failure
  с ground-check, арифметический `is`, индексирование клауз по первому
  аргументу.
- Наивная таблизация: answer tables + fixpoint; `ancestor` и
  grammar-парсер работают (не полная SLG suspension).
- Type checker: типы параметров отношений, проверка фактов/клауз,
  `solve` возвращает `List[Solution]` с полями `?var`, `each` обходит.
- 180 тестов; примеры `logic_ancestor.pl`, `logic_features.pl`,
  `logic_grammar.kn`.

**Зачем:** закрыть M5 acceptance: `ancestor`, грамматика парсера и
Datalog-разбор. Нативная кодогенерация логики пока не делается —
движок живёт в интерпретаторе, как и зафиксировано в дизайне.

## 2026-12-04 20:08 — M2e: stack effects, generic impl, defaults, numeric

- Пайплайны переведены на row-полиморфные стек-эффекты: значения копятся
  на стеке, функции потребляют верхние аргументы, явные аргументы
  пушатся слева направо, `..a` сохраняется; ошибки показывают эффект.
- Интерпретатор использует ту же стековую семантику и arity для builtin'ов,
  секций, конструкторов и trait-методов.
- `CheckOutput.effects` и `pl check --effects` печатают
  `(..a Inputs -- ..a Output)`.
- Generic `impl[T: Bound] Trait[Pattern]` с рекурсивным матчингом и
  проверкой bounds; интерпретатор подбирает generic impl по runtime-типу.
- Default-методы типажей: тело проверяется, impl может их не повторять,
  dispatch падает на default.
- `sum`/`abs`/`int`/`float` перегружены через `Sum`/`Num`/`ToInt`/`ToFloat`.
- 174 теста; примеры `stack_effects.pl`, `generic_impl.pl`,
  `numeric_overload.pl`.

**Зачем:** закрыть M2e acceptance: понятные ошибки стек-эффектов и
типизация generic-кода. Модульная видимость `mod`/`use` вынесена
в отдельную полировку, потому что требует полноценных namespaces.

## 2026-12-04 19:38 — стабильные native-тесты

- `run_command` в тестах повторяет запуск при `ETXTBSY` с короткой паузой.
- Это убирает редкие падения, когда параллельный тест ещё закрывает
  только что записанный ELF.
- 10 прогонов `pl-codegen` подряд без падений.

**Зачем:** тесты не должны зависеть от гонки файловой системы при
одновременном написании и запуске разных ELF.

## 2026-12-04 19:36 — M4 завершён

- M4 acceptance выполнен на x86-64 и ARM64: нативные hello/arith,
  строки, списки, записи, ADT/match, argv, panic/exit.
- ELF статический, с RX/RW-сегментами, section headers и entry point;
  `ldd` → `not a dynamic executable`.
- 164 теста; `clippy -D warnings` чист; все примеры проходят
  `pl check`/`pl run`, native-примеры собираются для обеих архитектур.
- DWARF/backtrace, envp/auxv, TLS и сигналы вынесены в позднюю полировку.

**Зачем:** зафиксировать завершение M4 и не смешивать обязательный
acceptance с необязательной отладочной инфраструктурой. Следующий
крупный блок — M2e (stack effects) или M5 (логика).

## 2026-12-04 19:35 — M4c.2b: ARM64

- `Target::Aarch64` в `pl_codegen::Options`, `pl build --target aarch64`.
- Cranelift AArch64 + ELF `EM_AARCH64`; линкер понимает
  `CALL26/JUMP26/ADRP/ADD_ABS_LO12_NC/LDST*_ABS_LO12_NC/ABS64`.
- Отдельные AArch64 syscall-заглушки: `_start`, write/exit, itoa,
  bump-alloc, Str/List runtime, argv, panic.
- Тест компилирует ARM64 ELF и запускает его через `qemu-aarch64-static`:
  строки, списки, ADT/match, аргументы.
- 164 теста.

**Зачем:** вторая целевая платформа из дизайна; заодно проверяется, что
IR и линкер не привязаны к одной архитектуре.

## 2026-12-04 19:26 — M4c.2a: release-оптимизация

- `pl_codegen::Options { optimize }`; `compile_with`.
- `pl build --release` включает Cranelift `opt_level=speed`, dev-сборка
  остаётся `none`.
- CLI-тест собирает hello с `--release` и запускает его.
- 164 теста.

**Зачем:** дать управляемый выбор между быстрой сборкой и оптимизированным
кодом до добавления ARM64/DWARF.

## 2026-12-04 19:24 — M4c.1: section headers и exit

- ELF-линкер строит `.text/.data/.bss/.runtime/.heap/.shstrtab`,
  `e_shoff/e_shnum/e_shstrndx`; `readelf -S` и section-to-segment
  mapping работают.
- Добавлен `exit(code: Int) -> Never`: type checker, интерпретатор
  (код возврата CLI) и native syscall exit.
- Native exit не печатает "after"; тест проверяет stdout и код 7.
- 164 теста.

**Зачем:** нормальные секции нужны для отладки, будущего DWARF и
внешних ELF-инструментов; `exit` завершает набор базовых runtime-функций.

## 2026-12-04 19:20 — M4b.2e: аргументы main и panic

- `_start` теперь передаёт argc/argv в сгенерированный `__pl_entry`.
- `pl_args_list` строит `[Str]` из argv (без argv[0]); `main(args: [Str])`
  получает его как обычный список.
- Добавлен `panic(Str)`: type checker/Never, интерпретатор возвращает
  runtime error, native пишет сообщение в stderr и завершает процесс
  с кодом 101.
- Добавлены примеры `native_adt.pl`, `native_strings.pl`; 163 теста.

**Зачем:** закрыть M4b: CLI-аргументы и аварийное завершение нужны
любому реальному бинарнику, а wrapper `__pl_entry` отделяет системный
entry-point от пользовательской сигнатуры `main`.

## 2026-12-04 19:13 — M4b.2d: ADT и match

- Мономорфные ADT: heap-блок `{tag, payload}`, `AdtMake`/`AdtTag`,
  конструкторы с полями, nullary-конструкторы.
- `match` lowered в цепочку проверок с bindings, guards и результатом:
  варианты ADT, литералы Int/Bool/Str, record-паттерны, wildcard.
- Runtime/IR: `FieldLoad` переиспользован для payload, tag хранится
  в первом слове.
- 162 теста; тест прогоняет `Maybe`, `Shape`, guards и record-паттерн.

**Зачем:** ADT и `match` — основная модель данных PL; без них нельзя
считать M4b закрытым. Реализация также проверяет ветвление, tag-диспетчеризацию
и связывание переменных в lowering'е.

## 2026-12-04 19:08 — M4b.2c: нативные записи

- Закрытые записи из полей `Int`/`Bool`/`Str` представлены heap-блоками.
- Layout канонизируется сортировкой полей по имени, поэтому структурно
  одинаковые записи получают один `RecordId`.
- `RecordMake`/`FieldLoad` в IR; поля читаются по смещению, Bool
  усекается из i64, записи передаются и возвращаются как указатели.
- 160 тестов; тест прогоняет запись-параметр, запись-результат и Bool-поле.

**Зачем:** записи — база для ADT, `match`, stdlib и аргументов `main`;
канонический layout также упрощает будущую структурную эквализацию.

## 2026-12-04 19:05 — M4b.2b: нативные списки и for

- Списки `[Int]`, `[Bool]`, `[Str]` представлены как `{len, data}` в heap.
- Литералы списков, `+` (concat), индексация с bounds-check, `len`.
- `for x in xs` с отдельным счётчиком, корректным `break`/`continue`
  и загрузкой элемента через runtime.
- Runtime: `pl_list_get`, `pl_list_concat`, использование `pl_alloc`.
- 158 тестов; тест прогоняет литералы, индексы, concat, `for` по Int/Str/Bool.

**Зачем:** списки — минимальная динамическая структура, нужная для
аргументов `main`, `match` по спискам и будущего stdlib. Заодно проверены
heap-аллокация, runtime-bounds-check и цикл lowering'а.

## 2026-12-04 19:00 — M4b.2a: heap и Str-значения

- Добавлен bump-аллокатор: фиксированный RW-сегмент 16 MiB, заголовок
  `{heap_cur, heap_end}` и syscall-заглушка `pl_alloc`.
- `Str` теперь значение-указатель на `{len: u64, bytes}`; статические
  строки получают такой же заголовок.
- Реализованы `+` (concat), `len`, `==`/`!=` и `println(Str)` для
  переменных; строки можно хранить в `let`, передавать и возвращать.
- ELF получил третий RW-сегмент под runtime-глобалы и heap.
- 156 тестов; новый тест собирает и запускает строковую программу.

**Зачем:** без строк и heap нельзя двигаться к спискам, записям, ADT и
`match`/`for`; заодно проверяется, что линкер умеет несколько сегментов
и runtime-данные по фиксированным адресам.

## 2026-12-04 18:51 — M4b.1: Bool-печать и RX/RW-сегменты

- `println(Bool)` lowered в ветвление с `PrintStr("true/false\n")`.
- ELF-линкер теперь строит два `PT_LOAD`: RX для кода и RW для данных,
  W^X больше не нарушается.
- Тест проверяет `p_flags` сегментов и отсутствие RWX.
- 154 теста.

**Зачем:** убрать первый архитектурный долг ELF (исполняемые данные)
и закрыть базовую печать всех скалярных типов до добавления аллокатора.

## 2026-12-04 18:44 — M4a: первый нативный ELF

- Добавлены `pl-ir` (core IR + lowering) и `pl-codegen` (Cranelift +
  собственный ELF-линкер + syscall-заглушки).
- `pl build` собирает статический x86-64 ELF без libc и системного `ld`.
- Нативно работают Int/Bool/(), функции, рекурсия, `let`/`:=`, `if`,
  `while`, `break`/`continue`, `println(Str)` и `println(Int)`.
- Добавлены `examples/native_hello.kn`, `examples/native_arith.kn`,
  CLI-тест сборки/запуска и тесты кодогенерации.

**Зачем:** закрыть первый шаг M4 и получить реальный нативный бинарник,
на котором можно проверять IR, ABI и линкер до добавления аллокатора
и сложных типов.

## 2026-12-04 18:15 — M3h: завершение borrow checker v1

- NLL в циклах/копиях/лямбдах, вложенный и динамический borrow splitting,
  строковые ссылки только для чтения.
- Проверка утечек linear на `return`, потребление linear в
  `while true { ...; break }`, списки linear-значений.
- File: запись в текущую позицию, `append`, `truncate`, проверки UTF-8.
- 143 теста; примеры `borrow_dynamic.pl`, `linear_loop.pl`,
  `file_write_modes.pl`.

**Зачем:** убрать оставшиеся консервативные места M3 и зафиксировать
семантику владения/заимствования до старта нативного бэкенда.

## 2026-12-04 17:29 — M3g: NLL и nested splitting

- NLL-release по последнему использованию для циклов, копий ссылок
  и сохранённых лямбд.
- Вложенный borrow splitting по полям и литеральным индексам.
- Запись в текущую позицию файла.

**Зачем:** сделать borrow checker пригодным для реального кода и
подготовить типы, которые затем понадобятся нативному lowering'у.

# M10 — журнал работ

Формат: время, что сделано, зачем, что это дало.

## 23:22–23:47 — Модульная видимость функций, типов, типажей и вариантов

**Что:** добавлены `function_modules`, `qualified_functions`, `type_modules`,
`qualified_types`, `variant_types`, `trait_modules`,
`qualified_traits`, `module_imports`, `module_type_imports`,
`module_trait_imports` и `current_module` в type checker. `mod`/`use`
теперь влияют на видимость функций, типов, вариантов и типажей:
private доступны только внутри модуля (и вложенным), `pub` — по
qualified-пути, `use path::name` даёт alias, `use path::*` импортирует
публичные имена. `pl run` по умолчанию делает type check; для старого
поведения есть `--no-check`.

**Зачем:** закрыть главный language-level gap M10: до этого `pub`/`use`
игнорировались, а все имена были плоскими.

**Что дало:** `pl check` и `pl run` отвергают `elf::secret()` снаружи,
`secret()` без `use`, `use elf::secret` для private; валидные
`use elf::header` и `use elf::*` работают. Для типов проверяются
private/pub, `use` и qualified-пути. Покрыто
`checks_module_visibility_and_use`, `checks_module_type_visibility`,
`checks_module_variant_visibility`, `checks_module_trait_visibility`.

**Ограничение:** методы типажей остаются глобальными именами, а не
полноценными namespace-методами.

## 23:26 — Отмена задач

**Что:** `TaskState` получил `Arc<AtomicBool>` cancel-флаг; добавлен
builtin `cancel(task)`. Проверка отмены вставлена в `eval_block`,
`while`, `for` и cooperative `sleep`; `cancel` ставит флаг и join'ит
задачу. Type checker считает `cancel` потребляющим `Task`.

**Зачем:** M6 оставлял задачи без отмены; долгие CPU/sleep-задачи
нельзя было остановить.

**Что дало:** busy-loop и `sleep(10000)` отменяются и завершаются;
`cancel(t); await t` отвергается как use-after-move. Покрыто
`checks_task_cancellation`, `runs_task_cancellation`.

**Ограничение:** отмена кооперативная; блокирующий TCP/fs не
прерывается, это не вытесняющая отмена.

## 23:29 — Nonblocking TCP

**Что:** добавлены `tcp_listener_nonblocking`, `tcp_stream_nonblocking`,
`tcp_accept_opt`, `tcp_read_opt`; `WouldBlock` возвращает `None`,
EOF/данные — `Some`. Типы `Option[TcpStream]`/`Option[Str]`.

**Зачем:** блокирующий TCP не даёт строить event-loop и обрабатывать
несколько соединений.

**Что дало:** можно опрашивать listener/stream без блокировки;
Rust-тест проверяет `None` до клиента, `Some` после подключения и
чтение данных; работает на интерпретаторе. Покрыто
`checks_nonblocking_tcp`, `runs_nonblocking_tcp`.

**Ограничение:** это nonblocking-примитивы, не epoll-реактор и не
отмена блокирующих read/write.

## 23:32 — DWARF line info

**Что:** `pl-codegen` получил зависимость `gimli`, `DebugFunction` в
`Options` и генератор `.debug_info/.debug_abbrev/.debug_line/
.debug_line_str/.debug_str`. `pl build` передаёт file/line/column
каждой top-level функции; линкер добавляет debug-секции.

**Зачем:** shadow-stack backtrace показывает кадры, но отладчикам нужен
стандартный DWARF; это закрывает debug-info часть M10.

**Что дало:** `readelf --debug-dump=decodedline/info` видит CU и
`DW_TAG_subprogram`; `addr2line -e binary <addr>` возвращает
`file:line` без предупреждений (DWARF v4). Покрыто
`emits_dwarf_line_info`.

**Ограничение:** размечаются начала функций, а не каждая инструкция;
нет variable location/DWARF expression.

## 23:50–23:54 — Native Char

**Что:** `Type::Char`/`ElemType::Char`, `Expr::Char`, Char-литералы в
`match`, списки Char и `pl_println_char` с UTF-8-кодированием на
x86-64/ARM64.

**Зачем:** native subset поддерживал Int/Bool/Str, но не Char, хотя
тип и литералы уже были в языке.

**Что дало:** native-программы печатают ASCII и Unicode (`é`, `😀`),
делают `match` по Char и обходят `[Char]`; добавлен
`runs_native_char`, проверено на обеих архитектурах.

**Ограничение:** нет Char↔Str в native и Char-интерполяции.

## 23:55–23:56 — Native Str-интерполяция

**Что:** `Expr::Str` в `pl-ir` разбирает `{name}` и `{{`/`}}`, склеивает
Str-переменные через `StrConcat`; format specs и не-Str значения
отвергаются с диагностикой. `println` с интерполяцией идёт через
`PrintStrValue`.

**Зачем:** native раньше либо печатал `{x}` литералом, либо запрещал
любые скобки; строковая интерполяция — базовый сценарий.

**Что дало:** native-программы печатают `hello, {name}!` и
`literal {braces}`; проверено x86-64/ARM64, покрыто
`runs_native_str_interpolation`.

## 00:02–00:04 — Native Int-интерполяция

**Что:** `pl_int_to_str` (x86-64/ARM64), `Inst::IntToStr` и поддержка
`{n}` для Int в native-интерполяции. Float/format specs пока
отвергаются.

**Зачем:** Int — самый частый случай после Str; без него
`"n = {n}"` не работал в native.

**Что дало:** `n = 42, neg = -7` на обеих архитектурах; покрыто
`runs_native_int_interpolation`.

## 00:05–00:06 — Native Bool/Char-интерполяция

**Что:** `pl_bool_to_str`, `pl_char_to_str`, `Inst::BoolToStr`/
`CharToStr`; `{flag}` и `{ch}` работают, Char кодируется в UTF-8.

**Зачем:** после Int оставались базовые типы; Bool/Char часто нужны
в логах.

**Что дало:** `flag = true/false`, `char = é` в native на x86-64 и
ARM64. Float и format specs пока отвергаются.

## 23:35–23:56 — Проверка

- 275 тестов, `clippy -D warnings` чист; пример `examples/modules.kn`
  проверяет видимость функций/типов/вариантов/типажей.
- Все примеры `pl check`/`pl run`.
- Native x86-64/ARM64 smoke, DWARF проверен вручную через
  `readelf`/`addr2line`.

## 2026-12-05 17:47–18:01 — Shared arena: free-list и copy-out

**Что:** заголовок арены расширен до 32 байт: bump offset, chunk
free-list, small-lock и small free-list. `pl_arena_alloc` использует
first-fit/split, `pl_arena_free` — top-rewind/merge; добавлены
`ArenaFree`, `AllocHeap`, `HeapStrClone`, `deep_copy_to_heap`.
`shared_get`/`mutex_get`/`rw_read`/`recv` копируют значение в
per-process heap, а `mutex_set`/`rw_write`/`recv`/`mutex_update`
освобождают старое arena-значение. Временные heap-значения после
deep-copy в shared-арену тоже освобождаются.

**Зачем:** закрыть ограничение «shared-arena значения живут до конца
процесса» и утечку временных списков в `mutex_set`/`send`.

**Что дало:** 1M циклов `mutex_set`/`mutex_get` + `send`/`recv` с
`[[Int]]` без OOM на x86-64/ARM64; 200k циклов map/push/reverse.
Тест `runs_native_drop_reclaims_memory` расширен.

## 2026-12-05 18:01–18:17 — Консервативный Drop handle-типов

**Что:** handle-типы (`Shared`/`Mutex`/`RwLock`/`Chan`/TCP) получили
консервативный Drop: если handle не «убегает» из функции, его
arena-блок, stored-значение и heap-обёртка освобождаются; если handle
передан в пользовательскую функцию, сохранён в агрегате или захвачен
`spawn` — он остаётся жить до конца процесса. `deep_free` больше не
трогает handle-поля; escape-пометки выставляются в `emit` для `Call`,
агрегатов, `HandleNew/Set`, `ChanSend`, `FieldStore`, `StoreRef`,
`Copy`, `FromRaw/ToRaw`, `FieldLoad`, `ListIndex`, `Await`.

**Зачем:** закрыть утечку immutable `Shared`-ячеек и handle-блоков в
циклах и убрать use-after-free/double-free, когда Copy-handle
передавался в функцию, которая его не использовала.

**Что дало:** 10M циклов `shared([i])` + `shared_get`, 1M циклов
создания `Mutex`/`Chan` без OOM на x86-64/ARM64; `handle_ignore`
больше не падает; alias/copy-семантика handle сохранена. Тест
`runs_native_handle_copy_semantics`, drop-тест расширен; 276 тестов.

**Ограничение:** handle, ушедший в агрегат/функцию/задачу, не
освобождается; для него нужен refcount или escape-анализ с
клонированием.

## 2026-12-05 18:17–18:55 — Native TCP epoll и кооперативная отмена

**Что:** добавлен `pl_tcp_wait(fd, events)` — `epoll_wait` с таймаутом
5 ms и проверкой per-task cancel-флага; используется в `tcp_accept`,
`tcp_read`, `tcp_read_line`, `tcp_write`. `TaskSelf` запоминает
текущую задачу в per-process global, cancel-флаг выделяется в
shared-арене на задачу. `pl_task_cancel` ставит флаг, до 20 ms ждёт
`wait4(WNOHANG)` с nanosleep, затем SIGTERM; `pl_task_release`
освобождает флаг.

**Зачем:** native TCP использовал только блокирующие syscalls и
отменялся немедленным SIGTERM; нужен epoll-wait и кооперативная
отмена, как в интерпретаторе.

**Что дало:** `cancel` блокирующего `tcp_accept`/`tcp_read`/`read_line`/
`write` завершает задачу без немедленного kill; 277 тестов, все
примеры native x86-64/ARM64. Исправлены ARM `x30` при вложенных `bl`
сохранение индекса `tcp_read_line` и reload длины `tcp_write` через epoll-wait.

**Ограничение:** fs-вызовы по-прежнему не прерываются; при отмене
задачи, не дошедшей до TCP-wait, через 20 ms всё ещё используется
SIGTERM.

## 2026-12-05 18:55–19:14 — Refcount handle-аргументов функций

**Что:** у блоков `Shared`/`Mutex`/`RwLock`/`Chan` появился атомарный
refcount (`Shared` — offset 8, Mutex/RwLock — 16, Chan — 544);
добавлены `HandleClone`/`HandleUnref`, стабы `pl_handle_clone`/
`pl_handle_unref`. Аргументы пользовательских функций передаются
клонами обёрток с `+1` к refcount; параметры-хэндлы принадлежат кале и
освобождаются на выходе (`HandleUnref`, при нуле — free блока и
stored-значения).

**Зачем:** handle, переданный в helper-функцию, раньше escape-ился и
жил до конца процесса; цикл `shared([i])` + `use_shared(s)` исчерпывал
арену.

**Что дало:** 1M циклов `shared`/`mutex`/`chan`, переданных в
helper-функцию, без OOM на x86-64/ARM64; 277 тестов, все примеры.
Ограничение: handle в агрегатах/возвратах/`spawn` и временные
значения read-only builtins пока живут до конца процесса.

## 2026-12-05 19:14–19:18 — Refcount возвращаемых handle

**Что:** `Return` для handle проверяет escape-множество: если значение
взято из агрегата/контейнера, возвращается refcount-клон обёртки
(`HandleClone` + `AdtMake`); иначе владение передаётся. `Call dst` для
не-async handle больше не помечается escaped.

**Зачем:** handle, возвращённый из функции, раньше оставался жить до
конца процесса; цикл `make()`/`identity()` исчерпывал арену.

**Что дало:** 1M циклов `make()`/`identity()` с `Shared[[Int]]` без OOM
на x86-64/ARM64; 277 тестов. Ограничение: handle в агрегатах/`spawn`
и временные значения read-only builtins пока живут до конца процесса.

## 2026-12-05 19:18–21:51 — Full native ownership

**Что:** `HandleWrap` выносит обёртки handle в arena; `deep_copy` и
`deep_free` клонируют/освобождают refcount handle во всех агрегатах.
Пользовательские списки/записи/ADT клонируют handle-поля; контейнеры
(`Shared`/`Mutex`/`Chan`) хранят arena-обёртки, getters клонируют в
heap, `recv` передаёт владение. Spawn deep-copy'ит все owned-memory
captures в child heap, очищает их на выходе и восстанавливает
parent-состояние; task slots получили free-list. Match освобождает
контейнер per-arm (если источник не заclaim'лен pattern-биндингом),
field/index не перемещают базу. List builtins (`map`/`where`/`take`/
`drop`/`head`/`last`/`push`/`each`/`fold`/`sum`/`join`) получили
ownership элементов; `ListConcat`/`StrConcat` освобождают временные
контейнеры/строки. Boxed locals (функции с refs) получили Drop:
unbox → deep_free → free box, с `moved_boxed`; `&`-аргументы не
боксятся зря, временные `&temp` освобождаются после statement.

**Зачем:** закрыть остаточные утечки/double-free в агрегатах,
контейнерах, spawn, text-функциях и функциях с refs.

**Что дало:** 278 тестов, clippy чист; все примеры native x86-64/ARM64,
включая calculator/tokenizer. Добавлен тест
`runs_native_full_handle_ownership`, drop-тест расширен.

**Ограничение:** пользовательские `&temp` Ref-боксы, fs-отмена и
borrowed-source edge cases в pipeline пока не покрыты.

## 2026-12-06 12:45–13:06 — Owned temporary refs и fs-отмена

**Что:** `&temp` Ref-боксы получили владение: `owned_refs`,
`owned_boxed_refs`, `claimed_refs`; Drop освобождает inner-значение и
box, alias не приводит к double-free, `&local` остаётся
заимствованным. Временные owned refs, переданные в пользовательскую
функцию, освобождаются после statement; `Return` передаёт владение.
Добавлен native-тест `cancels_native_blocking_file_io` для
`read_file`/`write_file` на FIFO.

**Зачем:** закрыть утечку Ref-боксов от `&temp` и зафиксировать
отмену блокирующего fs.

**Что дало:** 280 тестов, clippy чист, все примеры native
x86-64/ARM64. Осталось: owned Ref внутри агрегатов/возвратов,
borrowed-source pipelines, M5-polish/грамматика/линкер.

## 2026-12-06 13:06–13:25 — Non-ground logic answers, grammar и linker docs

**Что:** answer-таблицы `pl-logic` теперь хранят негрунтовые строки:
переменные канонизируются (`__tN`) для дедупликации и freshening'а
(`__c{call}_...`) при lookup. Добавлены тесты `query`/modules/
non-ground answers в интерпретаторе и native logic. Созданы
`docs/grammar.md` с golden AST (`crates/pl-parser/tests/golden/`) и
разбором всех `examples/*.kn`, а также `docs/linker.md` с раскладкой
сегментов, таблицей символов и поддерживаемыми x86-64/AArch64
релокациями.

**Зачем:** закрыть M5-polish в поддерживаемом подмножестве и
не-runtime пункты грамматики/линкера.

**Что дало:** 283 теста, clippy чист. M5-polish, грамматика и линкер
отмечены закрытыми; остаётся answer subsumption/restraint и owned Ref
в агрегатах/возвратах.

## 2026-12-06 13:25–13:40 — Owned Ref в агрегатах и возвратах

**Что:** immutable `&T` при упаковке в список/запись/ADT deep-copy'ится
в owned Ref-box; `deep_free` для immutable Ref освобождает inner и box.
Return immutable Ref возвращает owned-копию, caller помечает Call dst
owned. Mutable Ref остаётся transfer/leak.

**Зачем:** закрыть owned Ref внутри агрегатов и возвратов.

**Что дало:** 300k циклов `&temp` в списке/записи и `identity_ref` без
OOM; тест `runs_native_ref_ownership` расширен. Осталось: mutable Ref,
answer subsumption/restraint, borrowed-source pipelines.

## 2026-12-06 13:40–13:43 — Mutable refs, borrowed pipelines, answer subsumption

**Что:** валидные borrowed `&mut` в агрегатах/возвратах (`[&mut x]`,
`identity_mut`) работают; owned временная `&mut temp` в агрегате или
возврате отвергается диагностикой. Borrowed-source pipelines
поддержаны для `map`/`where`/`head`/`last`/`reverse`/`take`/`drop`/
`push`/`join`; добавлены pipeline-стадии `take(2)`/`drop(1)`/`push(x)`/
`join(sep)`. `pl-logic` получил answer subsumption: новая строка не
добавляется, если её покрывает существующая более общая.

**Зачем:** закрыть последние memory/pipeline/logic residuals.

**Что дало:** answer subsumption завершён compaction'ом таблиц после
fixpoint; 287 тестов, clippy чист, все примеры native x86-64/ARM64.
Перечисленные остатки закрыты.

## 2026-12-06 14:07–14:42 — Allocator magazine/coalescing и общий epoll reactor

**Что:** process heap получил per-task magazine (16 bins × 4) для
блоков ≤256 B и address-ordered free-list с two-sided coalescing,
top-rewind и flush magazine при освобождении верхнего блока. Shared
arena переведена на sorted free-list с coalescing и top-rewind.
Native TCP использует один epoll-fd на процесс, cached registration
(MOD с fallback DEL+ADD) и eventfd-пробуждение при `cancel`; 1 s
fallback timeout, 5 ms polling остаётся только без eventfd.
Добавлены тесты `runs_native_allocator_reuse`, двух TCP-подключений
и отмены TCP с клонированным listener.

**Зачем:** убрать O(n) поиск и фрагментацию, epoll-create на каждый
wait и 5 ms busy-poll при отмене.

**Что дало:** 289 тестов, clippy/fmt чисто, все примеры native
x86-64/ARM64. Следующее — true SLG restraint/suspension.

## 2026-12-06 14:42–14:51 — SLG answer restraint и suspension/resumption

**Что:** `add_rows` немедленно применяет answer restraint — новая более
общая строка удаляет уже добавленные более специфичные. Добавлены
unit-тесты restraint/вложенной subsumption и interp-тест трёхзвенного
цикла `a -> b -> c -> a` с base-фактами. Зафиксировано, что таблизация
использует SCC-level suspension/resumption: рекурсивные подцели видят
частичные таблицы и возобновляются delta-итерациями.

**Зачем:** закрыть restraint/suspension-часть SLG-подобной таблизации
без недокументированных обещаний полного top-down SLG.

**Что дало:** 291 тест, clippy/fmt чисто, примеры native x86-64/ARM64.

## 2026-12-06 14:51–15:00 — multi-error diagnostics и коды ошибок

**Что:** `pl-types::check_all` собирает ошибки независимых функций в
`CheckReport`; `pl-parser::parse_source_all` восстанавливается на
следующем top-level объявлении и возвращает несколько parse-ошибок.
CLI печатает все диагностики с кодами `PL0001` (lex), `PL0002`
(parse), `PL0100` (type), `PL0101` (unknown type/name), `PL0103`
(move/borrow), `PL0200` (runtime), `PL0300` (IR), `PL0301` (native
codegen). `pl parse` показывает частичный AST и все ошибки.

**Зачем:** одна ошибка за запуск замедляла разработку и скрывала
независимые проблемы.

**Что дало:** 294 теста, clippy/fmt чисто, примеры native x86-64/ARM64.

## 2026-12-06 15:00–15:27 — `@send`/`@sync`, function-типы и namespaces

**Что:** `@send`/`@sync` разбираются для функций, методов и типов.
Type checker проверяет параметры/возврат функций и поля типов; для
не-generic типов генерируется маркерный impl. Function-типы
`fn(T, ...) -> R` разбираются, проверяются и работают в интерпретаторе;
native получил `Inst::FuncAddr`/`Inst::CallIndirect` и поддерживает
именованные function pointers, higher-order функции и возврат функций
на x86-64/ARM64. Namespaces получили групповые импорты
`use m::{a, b}`, алиасы `use m::f as g`, вложенные модули и
qualified-имена; алиасы разрешаются в интерпретаторе и IR.

**Зачем:** закрыть language polish: атрибуты, function-типы и
namespaces.

**Что дало:** 302 теста, clippy/fmt чисто, примеры native x86-64/ARM64.
Native lambdas/closures как first-class значения остаются ограничением.

## 2026-12-06 15:27–15:47 — Остатки лимитов: SLG, diagnostics, lambdas, release

**Что:** позитивные страты таблизации переведены на top-down SLG:
per-relation таблицы, приостановка продолжений на рекурсивных подцелях и
возобновление при каждом новом ответе; страты с `cut`/`not` остаются на
SCC-fallback. Type checker собирает несколько ошибок внутри одной функции
по statement-уровню. `@send`/`@sync` на generic-типах генерируют условный
маркерный impl. Native поддерживает non-capturing lambdas (лифтинг в
синтетическую функцию + function pointer), capturing lambdas дают явную
диагностику. Release получил man-страницу и опциональную GPG-подпись.

**Зачем:** закрыть остаточные ограничения после пяти основных пунктов.

**Что дало:** 307 тестов, clippy/fmt чисто, примеры native x86-64/ARM64.

## 2026-12-06 18:13–18:36 — Base64-пример, `clone` и borrow-семантика

**Что:** добавлен `examples/base64.kn` с encoder/decoder и round-trip.
По ходу исправлены native-баги: возврат owned-значения через
`if`/рекурсию больше не освобождается при выходе функции; borrowed-view
boxed-локалей не попадает в temp-free; `pl_bytes_to_str` копирует
Bytes, а не возвращает view. Добавлен `clone(x)`, а `len`, `str`,
`print`/`println`, `type_of`, `assert_eq` и сравнения заимствуют
аргументы вместо перемещения.

**Зачем:** проверить язык на реальной задаче и убрать обнаруженные
ownership-дефекты/эргономические барьеры.

**Что дало:** 311 тестов, clippy/fmt чисто, все примеры native
x86-64/ARM64, base64 работает одинаково в interp и native.

## 2026-12-06 18:36–18:52 — Hexdump-пример

**Что:** добавлен `examples/hexdump.kn`: offset `%08x`, 16 байт в hex
с группами по 8, ASCII-колонка и padding. Без аргументов создаёт
демо-файл `/tmp/pl_hexdump_demo.bin` и печатает его дамп; с аргументом
дампит указанный файл. Добавлен native-тест `runs_native_hexdump_example`.

**Зачем:** ещё один реальный формат-вывод, проверка file I/O, bytes,
интерполяции с format specs и циклов.

**Что дало:** 312 тестов, clippy/fmt чисто, все примеры native
x86-64/ARM64; hexdump одинаков в interp и native.

## 2026-12-06 19:04–19:20 — Hexdump без хардкода: file/stdin

**Что:** `examples/hexdump.kn` больше не создаёт демо-файл. С
аргументом он дампит файл, без аргументов читает stdin. Добавлен
builtin `read_stdin_bytes() -> Bytes`: интерпретатор читает stdin до
EOF, native stub `pl_read_stdin` делает то же на fd 0 с ростом буфера
(x86-64 и ARM64). `verify.sh` запускает примеры с `/dev/null` и
smoke-тестирует stdin/file на release-бинаре.

**Зачем:** убрать хардкод и получить нормальный Unix-фильтр.

**Что дало:** 313 тестов, clippy/fmt чисто, все примеры native
x86-64/ARM64; `printf "Hello" | pl run examples/hexdump.kn` работает.

## 2026-12-06 19:20–19:28 — Termux/ARM64 host-default target

**Что:** `pl build` без `--target` выбирает архитектуру хоста:
`aarch64` на Termux/ARM64, `x86_64` на x86-64. В `docs/release.md`
добавлена Termux-инструкция: кросс-компиляция программы с x86-64
хоста и сборка самого компилятора на телефоне.

**Зачем:** на телефоне `pl build` по умолчанию не должен выдавать
x86-64 ELF.

**Что дало:** ARM64 ELF, собранный на x86-64, запускается на Termux;
313 тестов, clippy/fmt чисто.

## 2026-12-06 20:00–20:20 — CLI `skn`, язык Skein, `.kn`

**Что:** язык официально называется Skein; CLI-бинарь — `skn` с
алиасами `skein` и `pl`; исходники — `*.kn`, конфиги — `*.skn`.
`pl-cli` собирает `skn`, man-страница `skn.1`, install/package создают
symlink'и, release-тарбол называется `skein-<version>-<target>`,
GPG-переменная — `SKEIN_GPG_KEY`. Все примеры переименованы `.pl` →
`.kn`, команды в README/release обновлены на `skn`.

**Зачем:** зафиксировать имя языка и короткую удобную CLI-команду.

**Что дало:** 313 тестов, verify.sh ok, все примеры native x86-64/ARM64.

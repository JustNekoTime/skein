# Аудит ограничений PL

**Дата:** 2026-12-04, 22:43–23:00 (локальное время).
**Метод:** README/design/release/changelog, `rg` по `TODO`/`пока не`/`не поддерж`,
ручные проверки интерпретатора и native на x86-64/ARM64, полный `cargo test`,
`cargo clippy -D warnings`, все примеры `pl check`/`skn run`.

## Исправлено

| Время | Находка | Фикс и объяснение |
|---|---|---|
| 22:44 | Интерпретатор терял накопленный stdout при `exit`/`panic`. | `RuntimeError` получил `output`; `run`/`run_with_threads` сохраняют вывод до ошибки, CLI печатает его перед диагностикой. |
| 22:46 | `query` лексился, но парсер принимал только `solve`. | `TokenKind::Query` разобран как алиас `Expr::Solve`; добавлен parser-тест и использование в `logic_features.kn`. |
| 22:47 | Native shadow stack был на 512 кадров и молча обрезал стек. | Увеличен до 4096 кадров; runtime-глобалы и heap-start пересчитаны, x86-64/ARM64 проверены. |
| 22:48 | Калькулятор не поддерживал унарный минус. | В `Expr` добавлен `Neg`, `parse_factor` разбирает `-factor`, `eval` считает `0 - value`. |
| 22:50 | Native `div`/`mod` по нулю давали SIGFPE вместо PL-паники. | Codegen вставляет проверку нуля, вызывает `pl_panic("division by zero")` и trap; проверено на x86-64/ARM64. |
| 22:52 | Native не поддерживал list-паттерны и `..rest`. | Добавлены `Inst::ListSlice`, runtime `pl_list_slice`, lowering list-паттернов; рекурсивный `sum` работает. |
| 22:53 | Native не поддерживал or-паттерны; type checker не проверял одинаковость привязок. | Or-паттерны разворачиваются в отдельные ветви; type checker сравнивает наборы привязок и отвергает несовпадение. |
| 22:55 | Native не принимал пустые списки даже с аннотацией/типом параметра. | `lower_expr_expected` использует ожидаемый `Type::List`; работают `let xs: [Int] = []` и `f([])`. |
| 22:56 | Native add/sub/mul переполнялись молча; сдвиги не парсились и не проверялись. | Добавлены `sadd/ssub/smul_overflow`, проверка `div/mod` и диапазона сдвига; в парсер добавлены `<<`/`>>`. |
| 22:58 | Native interpolation молча печатала `{x}` как литерал. | Lowering теперь явно диагностирует `{`/`}` в native-строках вместо неверного вывода. |
| 22:58 | `skn run` не мог прогнать type checker. | Добавлен `skn run --check`; ошибки печатаются с span/suggestion до запуска. |
| 23:03 | Native list-паттерн с несколькими элементами делал `ListIndex` до проверки длины и мог аварийно выйти на коротком списке. | Добавлен `Inst::ListIndexSafe` + stub `pl_list_get_safe`, list-паттерны используют safe-индекс; `[a,b]` на `[1]` уходит в fallback. |
| 23:05 | `fn empty() -> [Int] { [] }` не lowering'ился, хотя тип известен из сигнатуры. | `lower_block_expected` использует return-тип для tail-выражения; пустой список в возврате работает на x86-64/ARM64. |
| 23:06 | Type checker не проверял имена в `"{x}"`: ошибка всплывала только в runtime. | `check_interpolation` проверяет имя/Show/suggestion; `pritnln` даёт подсказку `println`. |
| 23:08 | После проверки tail-типа сломался `fn f() -> Int { panic(...) }`: Unit от diverging-вызова считался ошибкой. | `expr_diverges`/`block_diverges` разрешают `panic`/`exit` в non-Unit return; CLI native panic-backtrace снова собирается. |
| 23:09 | `skn run --threads 2 --check` не распознавал `--check` после `--threads`. | Флаги разбираются циклом в любом порядке до аргументов программы. |
| 22:59 | После добавления `RuntimeError.output` clippy ругался на большой Err. | `early_return` упакован в `Box<Value>`; размер ошибки уменьшен, clippy снова чист. |

## Проверено и оставлено как осознанное ограничение

Это не дефекты, а границы текущего дизайна; они зафиксированы в README/design:

- **UTF-8:** строки индексируются по байтам, `Char` — по code point;
  графемные кластеры и `&mut` на индекс строки запрещены намеренно.
- **Линейность:** аффинные типы, `Task` линеен, generic `T` считается Copy.
- **Native subset:** Drop освобождает per-process heap; shared-get/read/
  recv копируют в heap, set/write/recv/update освобождают старое
  arena-значение; handle в агрегатах/контейнерах/`spawn` клонируются
  с refcount, getters копируют в heap, set/write/recv/update
  освобождают старое значение; list-builtins освобождают/клонируют
  элементы, `ListConcat`/`StrConcat` освобождают временные
  контейнеры/строки; boxed-локали функций с refs освобождаются.
  Native TCP использует общий epoll-fd с cached registration и
  eventfd-пробуждение при `cancel`; без eventfd остаётся 5 ms
  polling, с ним — 1 s fallback. `cancel` даёт 20 ms на
  кооперативный выход, затем SIGTERM; блокирующие fs-вызовы
  отменяются тем же SIGTERM.
  `&temp` Ref-боксы верхнего уровня и immutable Ref в агрегатах/
  возвратах освобождаются; валидные borrowed `&mut` в агрегатах/
  возвратах работают, owned `&mut temp` там же отвергается.
  Borrowed-source list pipelines поддержаны; exotic fold views — нет.
  `clone(x)` и borrowing-builtins (`len`, `str`, `print`/`println`,
  `type_of`, `assert_eq`, сравнения) не перемещают исходное значение;
  `bytes_to_str` копирует Bytes в Str.
- **TCP:** блокирующий API; native использует общий epoll reactor,
  cached registration и eventfd-отмену; fs-вызовы не прерываются.
- **Allocator:** main-процесс 8 MiB, каждая fork-задача 4 MiB из
  shared arena 64 MiB. Process heap: per-task magazine ≤256 B +
  address-ordered first-fit free-list с two-sided coalescing и
  top-rewind; shared arena: sorted free-list с coalescing и
  top-rewind.
- **ELF:** ELF64 little-endian, таблица секций; нет program headers/reлокаций
  в API stdlib.
- **M5:** позитивные страты используют top-down SLG: per-relation
  таблицы, приостановка продолжений и возобновление на каждом новом
  ответе. Страты с `cut`/`not` остаются на SCC-level bottom-up
  fallback. Answer subsumption немедленно применяет restraint и
  компактит таблицы после fixpoint.
- **Диагностика:** стабильные коды `PL0001/PL0002/PL0100/PL0101/PL0103/PL0105/PL0106/PL0107/PL0200/PL0300/PL0301`; multi-error собирается по независимым объявлениям/функциям и по statement-уровню внутри функции. Ошибки внутри одного выражения по-прежнему дают первую диагностику.
- **`@send`/`@sync`:** проверяются параметры/возврат функций и поля
  типов; для generic-типов генерируется условный маркерный impl
  (все параметры должны быть Send/Sync). Явного синтаксиса bounds у
  параметров типа пока нет.
- **Function-типы:** `fn(T) -> R` работают в интерпретаторе и native;
  именованные function pointers и non-capturing lambdas поддержаны.
  Capturing closures в native дают явную диагностику.
- **Namespaces:** `mod`/`use`/`pub`, групповые импорты и алиасы;
  runtime-объектов модулей нет, пространство имён остаётся плоским.
- **Release:** man-страница и опциональная GPG-подпись есть; package
  manager/`pl.toml` и LSP по-прежнему отсутствуют.

## M10 — прогресс

M10a–f.54 закрыты (см. [m10-log.md](m10-log.md)):

- видимость функций/типов/типажей/вариантов `mod`/`use`/`pub`, `skn run` с type check;
- cooperative `cancel`, nonblocking TCP;
- DWARF v4 line info;
- native Char/Float/Bytes/fs, nested ADT/records, интерполяция и Int-format specs;
- epoll-wait и отмена blocking TCP;
- envp/auxv, статический TLS и фатальные сигналы;
- стратифицированная таблизация, native последовательный async/text;
- постоянный epoll reactor с eventfd;
- SLG-подобная дельта-таблицация со стратификацией;
- native endian-операции, ELF magic и ELF-секции;
- native text remainder (`slice`/`replace`/`parse_float`/`fmt_fixed`/`split*`);
- native logic, параллельный fork-based async, blocking pool;
- native stdlib, pipelines/lambdas, Option/Result/`?`, tuples, file handles,
  nested/recursive generic ADTs/functions, traits, modules, open records,
  stack effects, TCP/Chan/Shared/Mutex, print, shared heap, references/
  borrowing, aggregate show/str, shared-arena chunk recycling, native Drop/
  free-list, shallow-free list containers, shared-arena copy-out/free, conservative handle Drop, native TCP epoll cancellation, handle refcount for function arguments/returns, full aggregate/container/spawn ownership, boxed-local Drop, list/text temporary ownership, owned temporary refs, non-ground logic answer tables, grammar/linker docs, owned aggregate/return refs, borrowed pipelines, answer subsumption/compaction.

M10f закрыт. Перечисленные memory/pipeline/logic остатки закрыты;
общие ограничения перечислены выше.

## Итог

На момент аудита: **217 тестов**, clippy чист, все примеры `check`/`run`,
native x86-64 и ARM64 проходят smoke-тесты, panic-backtrace и новые
проверки арифметики проверены на обеих архитектурах.

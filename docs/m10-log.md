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

- 266 тестов, `clippy -D warnings` чист; пример `examples/modules.pl`
  проверяет видимость функций/типов/вариантов/типажей.
- Все примеры `pl check`/`pl run`.
- Native x86-64/ARM64 smoke, DWARF проверен вручную через
  `readelf`/`addr2line`.

# M10 — журнал работ

Формат: время, что сделано, зачем, что это дало.

## 23:22 — Модульная видимость функций

**Что:** добавлены `function_modules`, `qualified_functions`,
`module_imports` и `current_module` в type checker. `mod`/`use` теперь
влияют на видимость функций: private доступны только внутри модуля
(и вложенным), `pub` — по qualified-пути, `use path::name` даёт alias,
`use path::*` импортирует публичные функции. `pl run` теперь по
умолчанию делает type check; для старого поведения есть `--no-check`.

**Зачем:** закрыть главный language-level gap M10: до этого `pub`/`use`
игнорировались, а все имена были плоскими.

**Что дало:** `pl check` и `pl run` отвергают `elf::secret()` снаружи,
`secret()` без `use`, `use elf::secret` для private; валидные
`use elf::header` и `use elf::*` работают. Покрыто
`checks_module_visibility_and_use`.

**Ограничение:** пока enforced только для функций; типы/типажи/варианты
пока остаются плоскими.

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

## 23:35 — Проверка

- 223 теста, `clippy -D warnings` чист.
- Все примеры `pl check`/`pl run`.
- Native x86-64/ARM64 smoke, DWARF проверен вручную через
  `readelf`/`addr2line`.

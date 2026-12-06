# Native ELF linker

Линкер живёт в `crates/pl-codegen/src/lib.rs` (`link_object`,
`apply_relocation*`). Он собирает статический ELF64 из object-файла
Cranelift, добавляет runtime-заглушки, runtime-глобалы, heap и
debug-секции. Динамического линкера и libc нет.

## Вход

- Object-файл Cranelift (`cranelift-object`) для x86-64 или AArch64.
- Runtime-заглушки `runtime/stubs.bin` / `runtime/stubs_aarch64.bin`,
  собранные из `stubs.s` / `stubs_aarch64.s`.
- `DebugFunction` из `pl build` (file/line/column) для DWARF v4.

Линкер читает секции object-файла:

| SectionKind | Куда попадает |
|---|---|
| `Text` | RX-сегмент, сразу после runtime-заглушек |
| `ReadOnlyData` | RW-сегмент (в текущей раскладке) |
| `Data` | RW-сегмент |
| `UninitializedData` (bss) | RW-сегмент, `mem_size > file_size` |
| прочие | не включаются, символы из них не экспортируются |

## Адреса и сегменты

```text
ELF_BASE             = 0x0040_0000
RUNTIME_BASE         = 0x0100_0000
RUNTIME_GLOBALS_SIZE = 24 + 4096*8 + 128 + 16*1024 + 256 + 8192
HEAP_SIZE            = 16 MiB
```

Раскладка:

```text
0x0040_0000  ELF header + program headers
             .text: runtime stubs, затем program .text
             (выравнивание 0x1000) .rodata/.data, затем .bss
0x0100_0000  runtime globals (RW)
             heap (RW, 16 MiB, в mem_size; в файле отсутствует)
```

Program headers:

1. `PT_LOAD` RX: заголовки + `.text` (flags `R|X`).
2. `PT_LOAD` RW: `.rodata`/`.data`/`.bss` (flags `R|W`), если есть.
3. `PT_LOAD` RW: runtime globals + heap (`RUNTIME_GLOBALS_SIZE +
   HEAP_SIZE`, flags `R|W`).

Runtime globals содержат указатели heap, арену задач, task slots,
TLS/sigaltstack и т.п.; их адреса фиксированы константами в
`stubs.s`/`stubs_aarch64.s` и не должны пересекаться с данными
программы. Линкер проверяет `bss_end <= RUNTIME_BASE`.

## Символы

- Локальные символы object-файла получают адрес `section.address +
  symbol.address`.
- Внешние символы разрешаются из таблицы `externals`: `_start`,
  `pl_print`, `pl_println_int`, `pl_panic`, `pl_exit`,
  `pl_trace_enter/leave` и все runtime-функции из `StubLayout`.
- `StubLayout` генерируется `runtime/gen_offsets.py` из собранных
  `stubs*.o`; смещения функций и `__pl_entry` relocation попадают в
  `runtime/offsets.rs`.
- `.symtab`/`.strtab` содержат имена функций для backtrace и ELF
  symbol lookup.

## Релокации

Линкер применяет релокации после раскладки секций. Addend берётся из
`Relocation::addend()` и, если релокация с implicit addend, из текущего
содержимого места.

### x86-64

Поддерживаются `RelocationKind::Relative`, `PltRelative`, `Absolute`
размером 32 и 64 бита. Значение:

```text
Relative/PltRelative: S + A - P
Absolute:             S + A
```

где `S` — адрес символа, `A` — addend, `P` — адрес места релокации.
32-битное значение проверяется на диапазон.

### AArch64

Поддерживаются ELF relocation types:

| Type | Имя | Применение |
|---|---|---|
| 257 | `R_AARCH64_ABS64` | 64-битный абсолютный адрес |
| 275 | `R_AARCH64_ADR_PREL_PG_HI21` | `adrp` (страница) |
| 277 | `R_AARCH64_ADD_ABS_LO12_NC` | `add` (младшие 12 бит) |
| 282/283 | `R_AARCH64_CALL26`/`JUMP26` | `bl`/`b` (±128 MiB) |
| 285 | `R_AARCH64_LDST64_ABS_LO12_NC` | 64-битный load/store |
| 286 | `R_AARCH64_LDST128_ABS_LO12_NC` | 128-битный load/store |

Неподдерживаемая релокация — ошибка компиляции, а не молчаливый
неверный адрес.

## Секции ELF

Линкер пишет заголовки секций:

- `.text`, `.data`, `.bss`, `.rodata` (если есть).
- `.runtime`/`.heap` — runtime-глобалы и heap (no-file / mem only).
- `.symtab`, `.strtab`, `.shstrtab`.
- DWARF v4: `.debug_info`, `.debug_abbrev`, `.debug_line`,
  `.debug_line_str`, `.debug_str` (если переданы `DebugFunction`).

`e_entry` указывает на `_start` в runtime-заглушках. `_start` вызывает
`__pl_entry`; адрес `__pl_entry` патчится через relocation, вычисленную
`gen_offsets.py`.

## Ограничения

- Только ELF64 little-endian, статическая сборка, без dynamic
  sections/PLT/GOT.
- Нет поддержки произвольных релокаций Cranelift: неизвестный тип —
  ошибка.
- `.rodata` в текущей раскладке попадает в RW-сегмент.
- Нет инкрементального линкера, LTO и секций `.eh_frame`.
- Линкер не выделен в отдельный crate `pl-linker`; код находится в
  `pl-codegen`.

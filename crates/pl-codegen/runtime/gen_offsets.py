#!/usr/bin/env python3
"""Generate runtime/offsets.rs and the two `.bin` blobs from the stub sources.

Run after editing stubs.s / stubs_aarch64.s. The script:

1. assembles both sources with `clang -target <triple>`, so an aarch64 host can
   produce the x86-64 blob (a native `as` cannot) and vice versa;
2. reads the ELF objects with the small reader below — no `objcopy`, `objdump`,
   `nm` or `readelf`, because the host binutils only understands its own
   architecture;
3. writes `.text` to stubs.bin / stubs_aarch64.bin, and the symbol and
   `__pl_entry` relocation offsets to offsets.rs, which pl-codegen includes.

Before this, the x86-64 path needed `as --64` (x86 host) and the aarch64 path
needed llvm-objcopy/llvm-nm; neither exists in every environment.
"""

from pathlib import Path
import os
import struct
import subprocess

ROOT = Path(__file__).resolve().parent
X86_OBJ = ROOT / "stubs_x86.o"
ARM_OBJ = ROOT / "stubs_aarch64.o"

FIELDS = [
    ("print", "pl_print"),
    ("print_int", "pl_println_int"),
    ("println_str", "pl_println_str"),
    ("str_concat", "pl_str_concat"),
    ("str_eq", "pl_str_eq"),
    ("str_len", "pl_str_len"),
    ("alloc", "pl_alloc"),
    ("free", "pl_free"),
    ("list_get", "pl_list_get"),
    ("list_concat", "pl_list_concat"),
    ("args_list", "pl_args_list"),
    ("panic", "pl_panic"),
    ("exit", "pl_exit"),
    ("trace_enter", "pl_trace_enter"),
    ("trace_leave", "pl_trace_leave"),
    ("list_slice", "pl_list_slice"),
    ("print_char", "pl_println_char"),
    ("int_to_str", "pl_int_to_str"),
    ("int_fmt", "pl_int_fmt"),
    ("bool_to_str", "pl_bool_to_str"),
    ("char_to_str", "pl_char_to_str"),
    ("print_float", "pl_println_float"),
    ("float_to_str", "pl_float_to_str"),
    ("bytes_get", "pl_bytes_get"),
    ("bytes_slice", "pl_bytes_slice"),
    ("bytes_patch", "pl_bytes_patch"),
    ("bytes_to_str", "pl_bytes_to_str"),
    ("bytes_display", "pl_bytes_display"),
    ("println_bytes", "pl_println_bytes"),
    ("read_file", "pl_read_file"),
    ("read_stdin", "pl_read_stdin"),
    ("write_file", "pl_write_file"),
    ("append_file", "pl_append_file"),
    ("file_exists", "pl_file_exists"),
    ("env_get", "pl_env_get"),
    ("raise", "pl_raise"),
    ("sleep", "pl_sleep"),
    ("str_starts", "pl_str_starts"),
    ("str_ends", "pl_str_ends"),
    ("str_trim", "pl_str_trim"),
    ("parse_int", "pl_parse_int"),
    ("parse_float", "pl_parse_float"),
    ("fmt_fixed", "pl_fmt_fixed"),
    ("read_u32", "pl_read_u32"),
    ("read_u64", "pl_read_u64"),
    ("write_u32", "pl_write_u32"),
    ("write_u64", "pl_write_u64"),
    ("elf_is_valid", "pl_elf_is_valid"),
    ("elf_section", "pl_elf_section"),
    ("str_slice", "pl_str_slice"),
    ("str_replace", "pl_str_replace"),
    ("str_split", "pl_str_split"),
    ("str_split_whitespace", "pl_str_split_whitespace"),
    ("spawn_begin", "pl_spawn_begin"),
    ("task_return", "pl_task_return"),
    ("task_await", "pl_task_await"),
    ("task_self", "pl_task_self"),
    ("task_cancel", "pl_task_cancel"),
    ("task_release", "pl_task_release"),
    ("list_reverse", "pl_list_reverse"),
    ("list_take", "pl_list_take"),
    ("list_drop", "pl_list_drop"),
    ("list_push", "pl_list_push"),
    ("list_range", "pl_list_range"),
    ("list_sum_int", "pl_list_sum_int"),
    ("list_sum_float", "pl_list_sum_float"),
    ("str_cmp", "pl_str_cmp"),
    ("str_chars", "pl_str_chars"),
    ("str_join", "pl_str_join"),
    ("str_find", "pl_str_find"),
    ("tcp_listen", "pl_tcp_listen"),
    ("tcp_accept", "pl_tcp_accept"),
    ("tcp_read", "pl_tcp_read"),
    ("tcp_read_line", "pl_tcp_read_line"),
    ("tcp_write", "pl_tcp_write"),
    ("tcp_local_addr", "pl_tcp_local_addr"),
    ("tcp_close", "pl_tcp_close"),
    ("tcp_nonblocking", "pl_tcp_nonblocking"),
    ("tcp_accept_opt", "pl_tcp_accept_opt"),
    ("tcp_read_opt", "pl_tcp_read_opt"),
    ("shared_new", "pl_shared_new"),
    ("shared_get", "pl_shared_get"),
    ("mutex_new", "pl_mutex_new"),
    ("mutex_get", "pl_mutex_get"),
    ("mutex_set", "pl_mutex_set"),
    ("mutex_lock", "pl_mutex_lock"),
    ("mutex_unlock", "pl_mutex_unlock"),
    ("chan_new", "pl_chan_new"),
    ("chan_send", "pl_chan_send"),
    ("chan_recv", "pl_chan_recv"),
    ("handle_clone", "pl_handle_clone"),
    ("handle_unref", "pl_handle_unref"),
    ("shared_copy_str", "pl_shared_copy_str"),
    ("arena_alloc", "pl_arena_alloc"),
    ("arena_clone_str", "pl_arena_clone_str"),
    ("arena_free", "pl_arena_free"),
    ("heap_clone_str", "pl_heap_clone_str"),
    ("list_get_safe", "pl_list_get_safe"),
]

OPTIONAL = {
    "println_str",
    "str_concat",
    "str_eq",
    "str_len",
    "alloc",
    "list_get",
    "list_concat",
    "args_list",
}

SHT_SYMTAB = 2
SHT_RELA = 4
SHN_UNDEF = 0


class Elf64:
    """Just enough of ELF64-LE to read `.text`, symbols and `__pl_entry`."""

    def __init__(self, path):
        self.data = Path(path).read_bytes()
        if self.data[:4] != b"\x7fELF" or self.data[4] != 2 or self.data[5] != 1:
            raise SystemExit(f"{path}: expected a 64-bit little-endian ELF object")
        (shoff,) = struct.unpack_from("<Q", self.data, 0x28)
        (shentsize,) = struct.unpack_from("<H", self.data, 0x3A)
        (shnum,) = struct.unpack_from("<H", self.data, 0x3C)
        (shstrndx,) = struct.unpack_from("<H", self.data, 0x3E)
        self.sections = []
        for index in range(shnum):
            base = shoff + index * shentsize
            (name,) = struct.unpack_from("<I", self.data, base)
            (kind,) = struct.unpack_from("<I", self.data, base + 4)
            (_, addr) = struct.unpack_from("<QQ", self.data, base + 8)
            (offset, size) = struct.unpack_from("<QQ", self.data, base + 24)
            (link, info) = struct.unpack_from("<II", self.data, base + 40)
            (_, entsize) = struct.unpack_from("<QQ", self.data, base + 48)
            self.sections.append(
                {
                    "name_offset": name,
                    "kind": kind,
                    "addr": addr,
                    "offset": offset,
                    "size": size,
                    "link": link,
                    "info": info,
                    "entsize": entsize,
                }
            )
        names = self.sections[shstrndx]
        self.shstr = self.data[names["offset"] : names["offset"] + names["size"]]

    def section_name(self, section):
        start = section["name_offset"]
        end = self.shstr.find(b"\0", start)
        return self.shstr[start:end].decode()

    def section(self, name):
        for section in self.sections:
            if self.section_name(section) == name:
                return section
        return None

    def contents(self, name):
        section = self.section(name)
        if section is None:
            raise SystemExit(f"no section `{name}`")
        return self.data[section["offset"] : section["offset"] + section["size"]]

    def symbols(self):
        """Defined symbols as `{name: address}`."""
        symtab = next((s for s in self.sections if s["kind"] == SHT_SYMTAB), None)
        if symtab is None:
            raise SystemExit("no symbol table")
        strtab = self.sections[symtab["link"]]
        strings = self.data[strtab["offset"] : strtab["offset"] + strtab["size"]]
        found = {}
        count = symtab["size"] // 24
        for index in range(count):
            base = symtab["offset"] + index * 24
            (name_offset,) = struct.unpack_from("<I", self.data, base)
            (shndx,) = struct.unpack_from("<H", self.data, base + 6)
            (value,) = struct.unpack_from("<Q", self.data, base + 8)
            if shndx == SHN_UNDEF or name_offset == 0:
                continue
            end = strings.find(b"\0", name_offset)
            name = strings[name_offset:end].decode()
            found[name] = value
        return found

    def relocations(self):
        """All `.text` relocation target names as `(offset, name)` pairs."""
        found = []
        for rela in (s for s in self.sections if s["kind"] == SHT_RELA):
            symtab = self.sections[rela["link"]]
            strtab = self.sections[symtab["link"]]
            strings = self.data[strtab["offset"] : strtab["offset"] + strtab["size"]]
            index_of = {}
            for index in range(symtab["size"] // 24):
                base = symtab["offset"] + index * 24
                (name_offset,) = struct.unpack_from("<I", self.data, base)
                if name_offset == 0:
                    continue
                end = strings.find(b"\0", name_offset)
                index_of[index] = strings[name_offset:end].decode()
            for index in range(rela["size"] // 24):
                base = rela["offset"] + index * 24
                (offset, info) = struct.unpack_from("<QQ", self.data, base)
                name = index_of.get(info >> 32)
                if name:
                    found.append((offset, name))
        return found

    def relocation_against(self, symbol):
        """Offset of the relocation whose target is `symbol`."""
        for offset, name in self.relocations():
            if name == symbol:
                return offset, self.symbols()
        raise SystemExit(f"no relocation against {symbol}")


def assemble(triple, source, output):
    clang = os.environ.get("CLANG", "clang")
    subprocess.run(
        [clang, "-target", triple, "-c", source, "-o", str(output)],
        cwd=ROOT,
        check=True,
        text=True,
        capture_output=True,
    )


def layout(symbols, prefix, runtime_bytes):
    missing = [sym for _, sym in FIELDS if sym not in symbols]
    if missing:
        raise SystemExit(f"{prefix}: missing symbols {missing}")
    lines = [
        f"const {prefix}_STUBS: StubLayout = StubLayout {{",
        f"    bytes: {runtime_bytes},",
    ]
    for field, sym in FIELDS:
        value = symbols[sym]
        if field in OPTIONAL:
            lines.append(f"    {field}: Some(0x{value:x}),")
        else:
            lines.append(f"    {field}: 0x{value:x},")
    lines.append("};")
    return "\n".join(lines)


def main():
    assemble("x86_64-linux-gnu", "stubs.s", X86_OBJ)
    assemble("aarch64-linux-gnu", "stubs_aarch64.s", ARM_OBJ)

    x86 = Elf64(X86_OBJ)
    arm = Elf64(ARM_OBJ)
    for arch, obj in (("x86-64", x86), ("aarch64", arm)):
        extra = [
            f"{offset:#x}:{name}"
            for offset, name in obj.relocations()
            if name != "__pl_entry"
        ]
        if extra:
            raise SystemExit(f"{arch}: unresolved stub relocations: {extra}")
    (ROOT / "stubs.bin").write_bytes(x86.contents(".text"))
    (ROOT / "stubs_aarch64.bin").write_bytes(arm.contents(".text"))

    x86_call, x86_symbols = x86.relocation_against("__pl_entry")
    arm_call, arm_symbols = arm.relocation_against("__pl_entry")

    text = [
        "// @generated by runtime/gen_offsets.py; do not edit manually.",
        f"const X86_ENTRY_CALL_OFFSET: usize = 0x{x86_call:x};",
        f"const AARCH64_ENTRY_CALL_OFFSET: usize = 0x{arm_call:x};",
        "",
        layout(x86_symbols, "X86", "RUNTIME_STUBS"),
        "",
        layout(arm_symbols, "AARCH64", "RUNTIME_STUBS_AARCH64"),
        "",
    ]
    (ROOT / "offsets.rs").write_text("\n".join(text))
    X86_OBJ.unlink(missing_ok=True)
    ARM_OBJ.unlink(missing_ok=True)
    print(
        f"gen_offsets: stubs.bin {len(x86.contents('.text'))} bytes, "
        f"stubs_aarch64.bin {len(arm.contents('.text'))} bytes, offsets.rs written"
    )


if __name__ == "__main__":
    main()

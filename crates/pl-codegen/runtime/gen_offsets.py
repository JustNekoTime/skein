#!/usr/bin/env python3
"""Generate runtime/offsets.rs from the stubs*.o objects.

Run after editing stubs.s/stubs_aarch64.s (build.sh and
build_aarch64.sh do this). The script builds both objects, reads symbol
addresses and the __pl_entry relocation offset, and writes offsets.rs,
which is included by pl-codegen/src/lib.rs. This removes manual constants
when _start changes.
"""

from pathlib import Path
import re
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

OPTIONAL = {"println_str", "str_concat", "str_eq", "str_len", "alloc",
            "list_get", "list_concat", "args_list"}


def run(args, **kwargs):
    return subprocess.run(args, check=True, text=True, capture_output=True, **kwargs).stdout


def symbols(obj, command):
    out = run(command + [str(obj)])
    found = {}
    for line in out.splitlines():
        if "pl_" not in line:
            continue
        parts = line.split()
        if len(parts) < 3:
            continue
        name = parts[-1]
        if not name.startswith("pl_"):
            continue
        try:
            found[name] = int(parts[0], 16)
        except ValueError:
            continue
    return found


def entry_call_offset(obj):
    out = run(["readelf", "-r", str(obj)])
    for line in out.splitlines():
        if "__pl_entry" in line:
            token = line.split()[0]
            return int(token, 16)
    raise SystemExit(f"no __pl_entry relocation in {obj}")


def layout(symbols, prefix, runtime_bytes):
    missing = [sym for _, sym in FIELDS if sym not in symbols]
    if missing:
        raise SystemExit(f"{prefix}: missing symbols {missing}")
    lines = [f"const {prefix}_STUBS: StubLayout = StubLayout {{",
             f"    bytes: {runtime_bytes},"]
    for field, sym in FIELDS:
        value = symbols[sym]
        if field in OPTIONAL:
            lines.append(f"    {field}: Some(0x{value:x}),")
        else:
            lines.append(f"    {field}: 0x{value:x},")
    lines.append("};")
    return "\n".join(lines)


def main():
    run(["as", "--64", "stubs.s", "-o", str(X86_OBJ)], cwd=ROOT)
    run(["clang", "-target", "aarch64-linux-gnu", "-c", "stubs_aarch64.s",
         "-o", str(ARM_OBJ)], cwd=ROOT)
    run(["objcopy", "-O", "binary", "--only-section=.text", str(X86_OBJ),
         "stubs.bin"], cwd=ROOT)
    run(["llvm-objcopy", "-O", "binary", "--only-section=.text", str(ARM_OBJ),
         "stubs_aarch64.bin"], cwd=ROOT)
    x86 = symbols(X86_OBJ, ["objdump", "-t"])
    arm = symbols(ARM_OBJ, ["llvm-nm", "-n"])
    x86_call = entry_call_offset(X86_OBJ)
    arm_call = entry_call_offset(ARM_OBJ)
    text = [
        "// @generated by runtime/gen_offsets.py; do not edit manually.",
        f"const X86_ENTRY_CALL_OFFSET: usize = 0x{x86_call:x};",
        f"const AARCH64_ENTRY_CALL_OFFSET: usize = 0x{arm_call:x};",
        "",
        layout(x86, "X86", "RUNTIME_STUBS"),
        "",
        layout(arm, "AARCH64", "RUNTIME_STUBS_AARCH64"),
        "",
    ]
    (ROOT / "offsets.rs").write_text("\n".join(text))
    X86_OBJ.unlink(missing_ok=True)
    ARM_OBJ.unlink(missing_ok=True)


if __name__ == "__main__":
    main()

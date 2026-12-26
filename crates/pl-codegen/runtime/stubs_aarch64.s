# AArch64 syscall stubs for M4c (minimal set: hello/arith).
# Build:
#   clang -target aarch64-linux-gnu -c stubs_aarch64.s -o stubs_aarch64.o
#   llvm-objcopy -O binary --only-section=.text stubs_aarch64.o stubs_aarch64.bin
.text

.set ARENA_BASE, 0x010080c0
.set ARENA_OFFSET, 0x010080c8

# _start: argc/argv from the stack, call __pl_entry, exit(x0).
.global _start
_start:
    ldr x0, [sp]
    add x1, sp, #8
    add x3, x0, #1
    add x2, x1, x3, lsl #3
    movz x9, #0x0100, lsl #16
    add x10, x9, #0x8000
    str x2, [x10, #0x18]
    mov x3, x2
.env_scan_a:
    ldr x4, [x3]
    cbz x4, .env_scan_done_a
    add x3, x3, #8
    b .env_scan_a
.env_scan_done_a:
    add x3, x3, #8
    str x3, [x10, #0x20]
    movz x5, #0x0100, lsl #16
    movk x5, #0x8040
    msr tpidr_el0, x5
    movz x9, #0x0100, lsl #16
    add x10, x9, #0x8000
    movz x11, #0x8100
    movk x11, #0x0100, lsl #16
    str x11, [x10, #0xa0]
    str wzr, [x10, #0xa8]
    mov x11, #16384
    str x11, [x10, #0xb0]
    mov x0, x10
    add x0, x0, #0xa0
    mov x1, #0
    mov x8, #132
    svc #0
    adr x11, pl_signal_handler
    str x11, [x10, #0x80]
    mov x11, #0x08000000
    str x11, [x10, #0x88]
    str xzr, [x10, #0x90]
    str xzr, [x10, #0x98]
    mov x0, #4
    add x1, x10, #0x80
    mov x2, #0
    mov x3, #8
    mov x8, #134
    svc #0
    mov x0, #7
    add x1, x10, #0x80
    mov x2, #0
    mov x3, #8
    mov x8, #134
    svc #0
    mov x0, #8
    add x1, x10, #0x80
    mov x2, #0
    mov x3, #8
    mov x8, #134
    svc #0
    mov x0, #11
    add x1, x10, #0x80
    mov x2, #0
    mov x3, #8
    mov x8, #134
    svc #0
    mov x0, #0
    mov x1, #0x4000000
    mov x2, #3
    mov x3, #0x21
    mov x4, #-1
    mov x5, #0
    mov x8, #222
    svc #0
    movz x9, #0x0100, lsl #16
    movz x10, #0x80c0
    add x9, x9, x10
    cmp x0, #0
    b.lt .arena_fail_a
    str x0, [x9]
    str xzr, [x0]
    str xzr, [x0, #8]
    str xzr, [x0, #16]
    str xzr, [x0, #24]
    b .arena_ready_a
.arena_fail_a:
    str xzr, [x9]
.arena_ready_a:
    movz x9, #0x0100, lsl #16
    movk x9, #0x80f0
    movn x10, #0
    str x10, [x9]
    ldr x0, [sp]
    add x1, sp, #8
    bl __pl_entry
    mov x8, #93
    svc #0

# pl_print(ptr, len): write(1, ptr, len)
.global pl_print
pl_print:
    mov x2, x1
    mov x1, x0
    mov x0, #1
    mov x8, #64
    svc #0
    ret

# pl_println_int(i64): decimal number + '\n'.
.global pl_println_int
pl_println_int:
    sub sp, sp, #64
    mov x9, #10
    mov x2, sp
    add x2, x2, #40
    mov x3, x2
    mov x4, x0
    cmp x4, #0
    b.ge .positive
    neg x4, x4
    mov x12, #1
    b .convert
.positive:
    mov x12, #0
.convert:
    udiv x10, x4, x9
    msub x11, x10, x9, x4
    add w11, w11, #48
    sub x2, x2, #1
    strb w11, [x2]
    mov x4, x10
    cbnz x4, .convert
    cmp x12, #0
    b.eq .write
    sub x2, x2, #1
    mov w11, #45
    strb w11, [x2]
.write:
    mov x1, x2
    sub x2, x3, x2
    mov x0, #1
    mov x8, #64
    svc #0
    mov w11, #10
    strb w11, [x3]
    mov x1, x3
    mov x2, #1
    mov x0, #1
    mov x8, #64
    svc #0
    add sp, sp, #64
    ret

# pl_exit(code)
.global pl_exit
pl_exit:
    mov x8, #93
    svc #0

# pl_panic(Str*): message to stderr + exit(101).
.global pl_panic
pl_panic:
    ldr x2, [x0]
    add x1, x0, #8
    mov x0, #2
    mov x8, #64
    svc #0
    sub sp, sp, #16
    mov w11, #10
    strb w11, [sp]
    mov x1, sp
    mov x2, #1
    mov x0, #2
    mov x8, #64
    svc #0
    add sp, sp, #16
    bl .Ltrace_dump_a
    mov x0, #101
    mov x8, #93
    svc #0

# pl_alloc(size) -> ptr: bump-allocator.
.global pl_alloc
pl_alloc:
.Lalloc_a:
    b .Lnew_alloc_a
    and x0, x0, #-16
    mov x14, x0
    movz x9, #0x0100, lsl #16
    movz x10, #0x80d8
    add x9, x9, x10
    ldr x10, [x9]
    mov x11, #0
.alloc_search_a:
    cbz x10, .alloc_bump_a
    ldr x12, [x10, #8]
    cmp x12, x14
    b.lo .alloc_next_a
    ldr x13, [x10]
    cbz x11, .alloc_head_a
    str x13, [x11]
    b .alloc_unlinked_a
.alloc_head_a:
    str x13, [x9]
.alloc_unlinked_a:
    add x15, x14, #16
    cmp x12, x15
    b.lo .alloc_return_a
    add x13, x10, x14
    sub x12, x12, x14
    str x12, [x13, #8]
    ldr x15, [x9]
    str x15, [x13]
    str x13, [x9]
.alloc_return_a:
    mov x0, x10
    ret
.alloc_next_a:
    mov x11, x10
    ldr x10, [x10]
    b .alloc_search_a
.alloc_bump_a:
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x14
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .alloc_oom
    str x11, [x9]
    mov x0, x10
    ret
.alloc_oom:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_free(ptr, size): return the block to the per-process free-list.
.global pl_free
pl_free:
.Lfree_a:
    b .Lnew_free_a
    movz x10, #0x80e0
    add x9, x9, x10
    ldr x10, [x9]
    cmp x0, x10
    b.lo .free_done_a
    movz x9, #0x0100, lsl #16
    ldr x11, [x9, #8]
    cmp x0, x11
    b.hs .free_done_a
    add x1, x1, #15
    and x1, x1, #-16
    cmp x1, #16
    b.hs .free_size_a
    mov x1, #16
.free_size_a:
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x0, x1
    cmp x11, x10
    b.ne .free_push_a
.free_rewind_a:
    str x0, [x9]
    movz x10, #0x80d8
    add x10, x9, x10
    ldr x10, [x10]
    mov x11, #0
.free_scan_a:
    cbz x10, .free_done_a
    ldr x12, [x10, #8]
    add x13, x10, x12
    cmp x13, x0
    b.eq .free_merge_a
    mov x11, x10
    ldr x10, [x10]
    b .free_scan_a
.free_merge_a:
    ldr x13, [x10]
    cbz x11, .free_merge_head_a
    str x13, [x11]
    b .free_merged_a
.free_merge_head_a:
    movz x14, #0x80d8
    add x14, x9, x14
    str x13, [x14]
.free_merged_a:
    mov x0, x10
    ldr x1, [x10, #8]
    b .free_rewind_a
.free_push_a:
    movz x10, #0x80d8
    add x10, x9, x10
    ldr x11, [x10]
    str x11, [x0]
    str x1, [x0, #8]
    str x0, [x10]
.free_done_a:
    ret

# pl_str_len(Str*) -> i64
.global pl_str_len
pl_str_len:
    ldr x0, [x0]
    ret

# pl_println_str(Str*)
.global pl_println_str
pl_println_str:
    ldr x2, [x0]
    add x1, x0, #8
    mov x0, #1
    mov x8, #64
    svc #0
    sub sp, sp, #16
    mov w11, #10
    strb w11, [sp]
    mov x1, sp
    mov x2, #1
    mov x0, #1
    mov x8, #64
    svc #0
    add sp, sp, #16
    ret

# pl_str_eq(a, b) -> Bool
.global pl_str_eq
pl_str_eq:
    ldr x2, [x0]
    ldr x3, [x1]
    cmp x2, x3
    b.ne .str_eq_false
    add x0, x0, #8
    add x1, x1, #8
    cbz x2, .str_eq_true
.str_eq_loop:
    ldrb w4, [x0]
    ldrb w5, [x1]
    cmp w4, w5
    b.ne .str_eq_false
    add x0, x0, #1
    add x1, x1, #1
    subs x2, x2, #1
    b.ne .str_eq_loop
.str_eq_true:
    mov w0, #1
    ret
.str_eq_false:
    mov w0, #0
    ret

# pl_str_concat(a, b) -> Str*
.global pl_str_concat
pl_str_concat:
    sub sp, sp, #64
    str x0, [sp]
    str x1, [sp, #8]
    ldr x2, [x0]
    ldr x3, [x1]
    str x2, [sp, #16]
    str x3, [sp, #24]
    add x4, x2, x3
    add x0, x4, #8
    add x0, x0, #15
    and x0, x0, #-16
    str x30, [sp, #40]
    bl .Lnew_alloc_a
    ldr x30, [sp, #40]
    mov x8, x0
    str x8, [sp, #32]
    ldr x2, [sp, #16]
    ldr x3, [sp, #24]
    add x4, x2, x3
    str x4, [x8]
    ldr x9, [sp]
    add x9, x9, #8
    add x10, x8, #8
    mov x11, x2
    cbz x11, .str_copy_b
.str_copy_a:
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    subs x11, x11, #1
    b.ne .str_copy_a
.str_copy_b:
    ldr x9, [sp, #8]
    add x9, x9, #8
    ldr x11, [sp, #24]
    cbz x11, .str_concat_done
.str_copy_b_loop:
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    subs x11, x11, #1
    b.ne .str_copy_b_loop
.str_concat_done:
    ldr x0, [sp, #32]
    add sp, sp, #64
    ret
.str_concat_oom:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_list_get(list, index) -> i64
.global pl_list_get
pl_list_get:
    ldr x2, [x0]
    cmp x1, x2
    b.hs .list_get_bad
    add x0, x0, #8
    ldr x0, [x0, x1, lsl #3]
    ret
.list_get_bad:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_list_concat(a, b) -> list*
.global pl_list_concat
pl_list_concat:
    sub sp, sp, #64
    str x0, [sp]
    str x1, [sp, #8]
    ldr x2, [x0]
    ldr x3, [x1]
    str x2, [sp, #16]
    str x3, [sp, #24]
    add x4, x2, x3
    lsl x0, x4, #3
    add x0, x0, #8
    add x0, x0, #15
    and x0, x0, #-16
    str x30, [sp, #40]
    bl .Lnew_alloc_a
    ldr x30, [sp, #40]
    mov x8, x0
    str x8, [sp, #32]
    ldr x4, [sp, #16]
    ldr x5, [sp, #24]
    add x4, x4, x5
    str x4, [x8]
    ldr x9, [sp]
    add x9, x9, #8
    add x10, x8, #8
    ldr x11, [sp, #16]
    cbz x11, .list_copy_b
.list_copy_a:
    ldr x12, [x9], #8
    str x12, [x10], #8
    subs x11, x11, #1
    b.ne .list_copy_a
.list_copy_b:
    ldr x9, [sp, #8]
    add x9, x9, #8
    ldr x11, [sp, #24]
    cbz x11, .list_concat_done
.list_copy_b_loop:
    ldr x12, [x9], #8
    str x12, [x10], #8
    subs x11, x11, #1
    b.ne .list_copy_b_loop
.list_concat_done:
    ldr x0, [sp, #32]
    add sp, sp, #64
    ret
.list_concat_oom:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_args_list(argc, argv) -> [Str]; argv[0] is skipped.
.global pl_args_list
pl_args_list:
    sub sp, sp, #96
    str x0, [sp]
    str x1, [sp, #8]
    mov x2, #0
    cmp x0, #1
    b.le .args_count_ready
    sub x2, x0, #1
.args_count_ready:
    str x2, [sp, #16]
    lsl x0, x2, #3
    add x0, x0, #8
    add x0, x0, #15
    and x0, x0, #-16
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .args_oom
    str x11, [x9]
    str x10, [sp, #24]
    ldr x2, [sp, #16]
    str x2, [x10]
    mov x11, #1
    str x11, [sp, #32]
.args_loop:
    ldr x11, [sp, #32]
    ldr x12, [sp]
    cmp x11, x12
    b.hs .args_done
    ldr x9, [sp, #8]
    ldr x10, [x9, x11, lsl #3]
    mov x12, #0
.args_strlen:
    ldrb w13, [x10, x12]
    cbz w13, .args_have_len
    add x12, x12, #1
    b .args_strlen
.args_have_len:
    str x10, [sp, #40]
    str x12, [sp, #48]
    add x0, x12, #8
    add x0, x0, #15
    and x0, x0, #-16
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .args_oom
    str x11, [x9]
    mov x8, x10
    ldr x2, [sp, #48]
    str x2, [x8]
    ldr x9, [sp, #40]
    add x10, x8, #8
    mov x11, x2
    cbz x11, .args_copied
.args_copy:
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    subs x11, x11, #1
    b.ne .args_copy
.args_copied:
    ldr x9, [sp, #24]
    add x9, x9, #8
    ldr x11, [sp, #32]
    sub x11, x11, #1
    str x8, [x9, x11, lsl #3]
    add x11, x11, #1
    add x11, x11, #1
    str x11, [sp, #32]
    b .args_loop
.args_done:
    ldr x0, [sp, #24]
    add sp, sp, #96
    ret
.args_oom:
    mov x0, #1
    mov x8, #93
    svc #0


# ---------------------------------------------------------------------
# Native backtrace: shadow stack of active Skein functions.
# pl_trace_enter(Str* name), pl_trace_leave(), pl_trace_dump().
# ---------------------------------------------------------------------
.global pl_trace_enter
pl_trace_enter:
    movz x9, #0x0100, lsl #16
    ldr x10, [x9, #0x10]
    cmp x10, #4096
    b.hs .trace_enter_done
    add x11, x9, #0x18
    str x0, [x11, x10, lsl #3]
    add x10, x10, #1
    str x10, [x9, #0x10]
.trace_enter_done:
    ret

.global pl_trace_leave
pl_trace_leave:
    movz x9, #0x0100, lsl #16
    ldr x10, [x9, #0x10]
    cbz x10, .trace_leave_done
    sub x10, x10, #1
    str x10, [x9, #0x10]
.trace_leave_done:
    ret

.local pl_trace_dump
pl_trace_dump:
.Ltrace_dump_a:
    movz x9, #0x0100, lsl #16
    ldr x12, [x9, #0x10]
    add x13, x9, #0x18
.trace_dump_loop:
    cbz x12, .trace_dump_done
    sub x12, x12, #1
    ldr x14, [x13, x12, lsl #3]
    ldr x2, [x14]
    add x1, x14, #8
    mov x0, #2
    mov x8, #64
    svc #0
    sub sp, sp, #16
    mov w11, #10
    strb w11, [sp]
    mov x1, sp
    mov x2, #1
    mov x0, #2
    mov x8, #64
    svc #0
    add sp, sp, #16
    b .trace_dump_loop
.trace_dump_done:
    ret


# pl_list_slice(list, start) -> a new list* with elements [start..].
.global pl_list_slice
pl_list_slice:
    sub sp, sp, #32
    str x0, [sp]
    str x1, [sp, #8]
    ldr x2, [x0]
    cmp x1, x2
    b.hi .slice_bad
    sub x2, x2, x1
    str x2, [sp, #16]
    add x0, x2, #1
    lsl x0, x0, #3
    add x0, x0, #15
    and x0, x0, #-16
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .slice_oom
    str x11, [x9]
    mov x8, x10
    ldr x2, [sp, #16]
    str x2, [x8]
    ldr x9, [sp]
    ldr x10, [sp, #8]
    add x9, x9, x10, lsl #3
    add x9, x9, #8
    add x10, x8, #8
    mov x11, x2
    cbz x11, .slice_done
.slice_copy:
    ldr x12, [x9], #8
    str x12, [x10], #8
    subs x11, x11, #1
    b.ne .slice_copy
.slice_done:
    mov x0, x8
    add sp, sp, #32
    ret
.slice_bad:
.slice_oom:
    mov x0, #1
    mov x8, #93
    svc #0


# pl_list_get_safe(list, index) -> i64; 0 when out of bounds.
.global pl_list_get_safe
pl_list_get_safe:
    ldr x2, [x0]
    cmp x1, x2
    b.hs .list_safe_zero
    add x0, x0, x1, lsl #3
    ldr x0, [x0, #8]
    ret
.list_safe_zero:
    mov x0, #0
    ret


# pl_println_char(codepoint): UTF-8 character + '\n'.
.global pl_println_char
pl_println_char:
    sub sp, sp, #32
    mov x9, x0
    add x10, sp, #0
    cmp x9, #0x80
    b.lo .char_ascii
    cmp x9, #0x800
    b.lo .char_two
    cmp x9, #0x10000
    b.lo .char_three
    lsr x11, x9, #18
    orr w11, w11, #0xF0
    strb w11, [x10]
    lsr x11, x9, #12
    and w11, w11, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #1]
    lsr x11, x9, #6
    and w11, w11, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #2]
    and w11, w9, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #3]
    mov x2, #4
    b .char_write
.char_three:
    lsr x11, x9, #12
    orr w11, w11, #0xE0
    strb w11, [x10]
    lsr x11, x9, #6
    and w11, w11, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #1]
    and w11, w9, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #2]
    mov x2, #3
    b .char_write
.char_two:
    lsr x11, x9, #6
    orr w11, w11, #0xC0
    strb w11, [x10]
    and w11, w9, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #1]
    mov x2, #2
    b .char_write
.char_ascii:
    strb w9, [x10]
    mov x2, #1
.char_write:
    mov x1, x10
    mov x0, #1
    mov x8, #64
    svc #0
    mov w11, #10
    strb w11, [sp, #4]
    add x1, sp, #4
    mov x2, #1
    mov x0, #1
    mov x8, #64
    svc #0
    add sp, sp, #32
    ret


# pl_int_to_str(i64) -> Str*.
.global pl_int_to_str
pl_int_to_str:
    sub sp, sp, #96
    mov x9, x0
    mov x8, #0
    cmp x9, #0
    b.ge .int_str_pos
    neg x9, x9
    mov x8, #1
.int_str_pos:
    add x10, sp, #72
    mov x11, x10
    mov x12, #10
.int_str_convert:
    udiv x13, x9, x12
    msub x14, x13, x12, x9
    add w14, w14, #48
    sub x11, x11, #1
    strb w14, [x11]
    mov x9, x13
    cbnz x9, .int_str_convert
    cbz x8, .int_str_len
    sub x11, x11, #1
    mov w14, #45
    strb w14, [x11]
.int_str_len:
    sub x2, x10, x11
    str x11, [sp, #80]
    str x2, [sp, #88]
    add x0, x2, #8
    add x0, x0, #15
    and x0, x0, #-16
    mov x15, x30
    bl .Lnew_alloc_a
    mov x30, x15
    mov x8, x0
    ldr x2, [sp, #88]
    str x2, [x8]
    ldr x9, [sp, #80]
    add x10, x8, #8
    mov x11, x2
    cbz x11, .int_str_done
.int_str_copy:
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    subs x11, x11, #1
    b.ne .int_str_copy
.int_str_done:
    mov x0, x8
    add sp, sp, #96
    ret
.int_str_oom:
    mov x0, #1
    mov x8, #93
    svc #0


# pl_bool_to_str(bool) -> Str*.
.global pl_bool_to_str
pl_bool_to_str:
    sub sp, sp, #32
    adr x9, .bool_false_data
    mov x2, #5
    cbz x0, .bool_alloc
    adr x9, .bool_true_data
    mov x2, #4
.bool_alloc:
    str x9, [sp]
    str x2, [sp, #8]
    add x0, x2, #8
    add x0, x0, #15
    and x0, x0, #-16
    mov x15, x30
    bl .Lnew_alloc_a
    mov x30, x15
    mov x8, x0
    ldr x2, [sp, #8]
    str x2, [x8]
    ldr x9, [sp]
    add x10, x8, #8
    mov x11, x2
.bool_copy:
    cbz x11, .bool_done
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    subs x11, x11, #1
    b.ne .bool_copy
.bool_done:
    mov x0, x8
    add sp, sp, #32
    ret
.bool_oom:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_char_to_str(codepoint) -> Str*.
.global pl_char_to_str
pl_char_to_str:
    sub sp, sp, #48
    mov x9, x0
    add x10, sp, #0
    cmp x9, #0x80
    b.lo .charstr_ascii
    cmp x9, #0x800
    b.lo .charstr_two
    cmp x9, #0x10000
    b.lo .charstr_three
    lsr x11, x9, #18
    orr w11, w11, #0xF0
    strb w11, [x10]
    lsr x11, x9, #12
    and w11, w11, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #1]
    lsr x11, x9, #6
    and w11, w11, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #2]
    and w11, w9, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #3]
    mov x2, #4
    b .charstr_alloc
.charstr_three:
    lsr x11, x9, #12
    orr w11, w11, #0xE0
    strb w11, [x10]
    lsr x11, x9, #6
    and w11, w11, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #1]
    and w11, w9, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #2]
    mov x2, #3
    b .charstr_alloc
.charstr_two:
    lsr x11, x9, #6
    orr w11, w11, #0xC0
    strb w11, [x10]
    and w11, w9, #0x3F
    orr w11, w11, #0x80
    strb w11, [x10, #1]
    mov x2, #2
    b .charstr_alloc
.charstr_ascii:
    strb w9, [x10]
    mov x2, #1
.charstr_alloc:
    str x2, [sp, #32]
    add x0, x2, #8
    add x0, x0, #15
    and x0, x0, #-16
    mov x15, x30
    bl .Lnew_alloc_a
    mov x30, x15
    mov x8, x0
    ldr x2, [sp, #32]
    str x2, [x8]
    add x10, x8, #8
    add x9, sp, #0
    mov x11, x2
.charstr_copy:
    cbz x11, .charstr_done
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    subs x11, x11, #1
    b.ne .charstr_copy
.charstr_done:
    mov x0, x8
    add sp, sp, #48
    ret
.charstr_oom:
    mov x0, #1
    mov x8, #93
    svc #0


# pl_println_float(f64): 6 digits after the decimal point + '\n'.
.global pl_println_float
pl_println_float:
    sub sp, sp, #16
    str x30, [sp, #8]
    bl .float_to_str_local
    mov x1, x0
    ldr x2, [x1]
    add x1, x1, #8
    mov x0, #1
    mov x8, #64
    svc #0
    mov w11, #10
    strb w11, [sp]
    mov x1, sp
    mov x2, #1
    mov x0, #1
    mov x8, #64
    svc #0
    ldr x30, [sp, #8]
    add sp, sp, #16
    ret

.global pl_float_to_str
pl_float_to_str:
.local .float_to_str_local
.float_to_str_local:
    sub sp, sp, #192
    movz x9, #0x4240
    movk x9, #0xF, lsl #16
    scvtf d1, x9
    fmul d0, d0, d1
    fcvtzs x9, d0
    mov x8, #0
    cmp x9, #0
    b.ge .floatstr_pos
    neg x9, x9
    mov x8, #1
.floatstr_pos:
    add x10, sp, #128
    mov x11, x10
    mov x12, #10
.floatstr_convert:
    udiv x13, x9, x12
    msub x14, x13, x12, x9
    add w14, w14, #48
    sub x11, x11, #1
    strb w14, [x11]
    mov x9, x13
    cbnz x9, .floatstr_convert
.floatstr_pad:
    sub x2, x10, x11
    cmp x2, #7
    b.ge .floatstr_format
    sub x11, x11, #1
    mov w14, #48
    strb w14, [x11]
    b .floatstr_pad
.floatstr_format:
    sub x3, x2, #6
    mov x4, sp
    cbz x8, .floatstr_no_sign
    mov w14, #45
    strb w14, [x4], #1
.floatstr_no_sign:
    mov x5, x3
.floatstr_int_copy:
    cbz x5, .floatstr_dot
    ldrb w14, [x11], #1
    strb w14, [x4], #1
    sub x5, x5, #1
    b .floatstr_int_copy
.floatstr_dot:
    mov w14, #46
    strb w14, [x4], #1
    mov x5, #6
.floatstr_frac_copy:
    cbz x5, .floatstr_trim
    ldrb w14, [x11], #1
    strb w14, [x4], #1
    sub x5, x5, #1
    b .floatstr_frac_copy
.floatstr_trim:
    mov x2, sp
    sub x2, x4, x2
    cmp x2, #1
    b.le .floatstr_alloc
    ldrb w14, [x4, #-1]
    cmp w14, #48
    b.ne .floatstr_trim_dot
    sub x4, x4, #1
    sub x2, x2, #1
    b .floatstr_trim
.floatstr_trim_dot:
    ldrb w14, [x4, #-1]
    cmp w14, #46
    b.ne .floatstr_alloc
    sub x4, x4, #1
    sub x2, x2, #1
.floatstr_alloc:
    mov x2, sp
    sub x2, x4, x2
    str x2, [sp, #160]
    add x0, x2, #8
    add x0, x0, #15
    and x0, x0, #-16
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .floatstr_oom
    str x11, [x9]
    mov x8, x10
    ldr x2, [sp, #160]
    str x2, [x8]
    add x10, x8, #8
    add x9, sp, #0
    mov x11, x2
.floatstr_copy:
    cbz x11, .floatstr_done
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    sub x11, x11, #1
    b .floatstr_copy
.floatstr_done:
    mov x0, x8
    add sp, sp, #192
    ret
.floatstr_oom:
    mov x0, #1
    mov x8, #93
    svc #0

.local .bool_true_data
.bool_true_data:
    .ascii "true"
.local .bool_false_data
.bool_false_data:
    .ascii "false"


# pl_int_fmt(i64 value, i64 base, i64 width, i64 uppercase) -> Str*.
.balign 4
.global pl_int_fmt
pl_int_fmt:
    sub sp, sp, #96
    mov x9, x0
    mov x10, x1
    mov x11, x2
    mov x12, x3
    mov x15, #0
    cmp x10, #10
    b.ne .ifmt_setup
    cmp x9, #0
    b.ge .ifmt_setup
    neg x9, x9
    mov x15, #1
.ifmt_setup:
    add x13, sp, #64
    mov x14, x13
    cbnz x9, .ifmt_loop
    sub x14, x14, #1
    mov w16, #48
    strb w16, [x14]
    b .ifmt_pad
.ifmt_loop:
    udiv x16, x9, x10
    msub x17, x16, x10, x9
    cmp x17, #10
    b.lo .ifmt_digit
    add w17, w17, #87
    cbz x12, .ifmt_store
    sub w17, w17, #32
    b .ifmt_store
.ifmt_digit:
    add w17, w17, #48
.ifmt_store:
    sub x14, x14, #1
    strb w17, [x14]
    mov x9, x16
    cbnz x9, .ifmt_loop
.ifmt_pad:
    sub x6, x13, x14
    cbz x15, .ifmt_pad_check
    add x6, x6, #1
.ifmt_pad_check:
    cmp x6, x11
    b.hs .ifmt_sign
    sub x14, x14, #1
    mov w16, #48
    strb w16, [x14]
    add x6, x6, #1
    b .ifmt_pad_check
.ifmt_sign:
    cbz x15, .ifmt_len
    sub x14, x14, #1
    mov w16, #45
    strb w16, [x14]
.ifmt_len:
    sub x2, x13, x14
    str x14, [sp, #72]
    str x2, [sp, #80]
    add x0, x2, #8
    add x0, x0, #15
    and x0, x0, #-16
    str x30, [sp, #88]
    bl .Lnew_alloc_a
    ldr x30, [sp, #88]
    mov x8, x0
    ldr x2, [sp, #80]
    str x2, [x8]
    ldr x9, [sp, #72]
    add x10, x8, #8
    mov x11, x2
    cbz x11, .ifmt_done
.ifmt_copy:
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    subs x11, x11, #1
    b.ne .ifmt_copy
.ifmt_done:
    mov x0, x8
    add sp, sp, #96
    ret
.ifmt_oom:
    mov x0, #1
    mov x8, #93
    svc #0


# pl_bytes_get(Bytes*, i64) -> i64.
.balign 4
.global pl_bytes_get
pl_bytes_get:
    ldr x9, [x0]
    cmp x1, x9
    b.hs .bytes_get_err
    add x10, x0, #8
    ldrb w0, [x10, x1]
    ret
.bytes_get_err:
    adr x1, .bytes_get_msg
    mov x2, #29
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

# pl_bytes_slice(Bytes*, i64 start, i64 end) -> Bytes*.
.balign 4
.global pl_bytes_slice
pl_bytes_slice:
    ldr x9, [x0]
    cmp x1, x2
    b.hi .bytes_slice_err
    cmp x2, x9
    b.hi .bytes_slice_err
    sub x16, x2, x1
    mov x13, x0
    add x0, x16, #8
    add x0, x0, #15
    and x0, x0, #-16
    mov x15, x30
    bl .Lnew_alloc_a
    mov x30, x15
    mov x14, x0
    str x16, [x14]
    add x9, x13, #8
    add x9, x9, x1
    add x10, x14, #8
    mov x11, x16
.bytes_slice_copy:
    cbz x11, .bytes_slice_done
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    sub x11, x11, #1
    b .bytes_slice_copy
.bytes_slice_done:
    mov x0, x14
    ret
.bytes_slice_err:
    adr x1, .bytes_slice_msg
    mov x2, #26
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

# pl_bytes_patch(Bytes*, i64 offset, Bytes*) -> Bytes*.
.balign 4
.global pl_bytes_patch
pl_bytes_patch:
    ldr x9, [x0]
    ldr x10, [x2]
    cmp x1, x9
    b.hi .bytes_patch_err
    sub x11, x9, x1
    cmp x10, x11
    b.hi .bytes_patch_err
    mov x16, x0
    mov x17, x9
    mov x13, x2
    mov x14, x1
    mov x15, x10
    sub sp, sp, #16
    str x30, [sp]
    add x0, x17, #8
    add x0, x0, #15
    and x0, x0, #-16
    bl .Lnew_alloc_a
    str x17, [x0]
    add x11, x16, #8
    add x10, x0, #8
    mov x12, x17
.bytes_patch_orig:
    cbz x12, .bytes_patch_repl
    ldrb w9, [x11], #1
    strb w9, [x10], #1
    sub x12, x12, #1
    b .bytes_patch_orig
.bytes_patch_repl:
    add x11, x13, #8
    add x10, x0, #8
    add x10, x10, x14
    mov x12, x15
.bytes_patch_copy:
    cbz x12, .bytes_patch_done
    ldrb w9, [x11], #1
    strb w9, [x10], #1
    sub x12, x12, #1
    b .bytes_patch_copy
.bytes_patch_done:
    ldr x30, [sp]
    add sp, sp, #16
    ret
.bytes_patch_err:
    adr x1, .bytes_patch_msg
    mov x2, #26
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

# pl_bytes_to_str(Bytes*) -> Str*; validates UTF-8.
.balign 4
.global pl_bytes_to_str
pl_bytes_to_str:
    mov x9, x0
    ldr x10, [x9]
    add x11, x9, #8
.bytes_utf8_loop:
    cbz x10, .bytes_utf8_ok
    ldrb w12, [x11]
    cmp w12, #0x80
    b.lo .bytes_utf8_one
    cmp w12, #0xC2
    b.lo .bytes_utf8_bad
    cmp w12, #0xE0
    b.lo .bytes_utf8_two
    cmp w12, #0xF0
    b.lo .bytes_utf8_three
    cmp w12, #0xF5
    b.lo .bytes_utf8_four
    b .bytes_utf8_bad
.bytes_utf8_one:
    add x11, x11, #1
    sub x10, x10, #1
    b .bytes_utf8_loop
.bytes_utf8_two:
    cmp x10, #2
    b.lo .bytes_utf8_bad
    ldrb w13, [x11, #1]
    and w13, w13, #0xC0
    cmp w13, #0x80
    b.ne .bytes_utf8_bad
    add x11, x11, #2
    sub x10, x10, #2
    b .bytes_utf8_loop
.bytes_utf8_three:
    cmp x10, #3
    b.lo .bytes_utf8_bad
    ldrb w13, [x11, #1]
    cmp w12, #0xE0
    b.ne .bytes_utf8_three_not_e0
    cmp w13, #0xA0
    b.lo .bytes_utf8_bad
    cmp w13, #0xBF
    b.hi .bytes_utf8_bad
    b .bytes_utf8_three_last
.bytes_utf8_three_not_e0:
    cmp w12, #0xED
    b.ne .bytes_utf8_three_any
    cmp w13, #0x80
    b.lo .bytes_utf8_bad
    cmp w13, #0x9F
    b.hi .bytes_utf8_bad
    b .bytes_utf8_three_last
.bytes_utf8_three_any:
    and w13, w13, #0xC0
    cmp w13, #0x80
    b.ne .bytes_utf8_bad
.bytes_utf8_three_last:
    ldrb w13, [x11, #2]
    and w13, w13, #0xC0
    cmp w13, #0x80
    b.ne .bytes_utf8_bad
    add x11, x11, #3
    sub x10, x10, #3
    b .bytes_utf8_loop
.bytes_utf8_four:
    cmp x10, #4
    b.lo .bytes_utf8_bad
    ldrb w13, [x11, #1]
    cmp w12, #0xF0
    b.ne .bytes_utf8_four_not_f0
    cmp w13, #0x90
    b.lo .bytes_utf8_bad
    cmp w13, #0xBF
    b.hi .bytes_utf8_bad
    b .bytes_utf8_four_last
.bytes_utf8_four_not_f0:
    cmp w12, #0xF4
    b.ne .bytes_utf8_four_any
    cmp w13, #0x80
    b.lo .bytes_utf8_bad
    cmp w13, #0x8F
    b.hi .bytes_utf8_bad
    b .bytes_utf8_four_last
.bytes_utf8_four_any:
    and w13, w13, #0xC0
    cmp w13, #0x80
    b.ne .bytes_utf8_bad
.bytes_utf8_four_last:
    ldrb w13, [x11, #2]
    and w13, w13, #0xC0
    cmp w13, #0x80
    b.ne .bytes_utf8_bad
    ldrb w13, [x11, #3]
    and w13, w13, #0xC0
    cmp w13, #0x80
    b.ne .bytes_utf8_bad
    add x11, x11, #4
    sub x10, x10, #4
    b .bytes_utf8_loop
.bytes_utf8_ok:
    ldr x10, [x9]
    mov x16, x9
    mov x17, x10
    add x0, x17, #8
    add x0, x0, #15
    and x0, x0, #-16
    mov x15, x30
    bl .Lnew_alloc_a
    mov x30, x15
    str x17, [x0]
    add x11, x16, #8
    add x12, x0, #8
    mov x10, x17
.bytes_utf8_copy:
    cbz x10, .bytes_utf8_copy_done
    ldrb w13, [x11], #1
    strb w13, [x12], #1
    sub x10, x10, #1
    b .bytes_utf8_copy
.bytes_utf8_copy_done:
    ret
.bytes_utf8_bad:
    adr x1, .bytes_utf8_msg
    mov x2, #27
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

# pl_bytes_display(Bytes*) -> Str*; format b"..." with \xNN.
.balign 4
.global pl_bytes_display
pl_bytes_display:
    mov x9, x0
    ldr x10, [x9]
    lsl x11, x10, #2
    add x11, x11, #3
    add x11, x11, #8
    add x11, x11, #15
    and x11, x11, #-16
    movz x12, #0x0100, lsl #16
    ldr x13, [x12]
    add x14, x13, x11
    ldr x15, [x12, #8]
    cmp x14, x15
    b.hi .bytes_oom
    str x14, [x12]
    mov x14, x13
    add x15, x14, #8
    mov w16, #98
    strb w16, [x15]
    mov w16, #34
    strb w16, [x15, #1]
    add x15, x15, #2
    mov x17, #0
.bytes_display_loop:
    cmp x17, x10
    b.hs .bytes_display_end
    add x6, x9, #8
    ldrb w7, [x6, x17]
    cmp w7, #0x20
    b.lo .bytes_display_escape
    cmp w7, #0x7e
    b.hi .bytes_display_escape
    cmp w7, #34
    b.eq .bytes_display_quote
    cmp w7, #92
    b.eq .bytes_display_slash
    strb w7, [x15]
    add x15, x15, #1
    b .bytes_display_next
.bytes_display_slash:
    mov w6, #92
    strb w6, [x15]
    strb w6, [x15, #1]
    add x15, x15, #2
    b .bytes_display_next
.bytes_display_quote:
    mov w6, #92
    strb w6, [x15]
    mov w6, #34
    strb w6, [x15, #1]
    add x15, x15, #2
    b .bytes_display_next
.bytes_display_escape:
    mov w6, #92
    strb w6, [x15]
    mov w6, #120
    strb w6, [x15, #1]
    lsr w6, w7, #4
    cmp w6, #10
    b.lo .bytes_display_high_digit
    add w6, w6, #87
    b .bytes_display_high_store
.bytes_display_high_digit:
    add w6, w6, #48
.bytes_display_high_store:
    strb w6, [x15, #2]
    and w7, w7, #0xF
    cmp w7, #10
    b.lo .bytes_display_low_digit
    add w7, w7, #87
    b .bytes_display_low_store
.bytes_display_low_digit:
    add w7, w7, #48
.bytes_display_low_store:
    strb w7, [x15, #3]
    add x15, x15, #4
.bytes_display_next:
    add x17, x17, #1
    b .bytes_display_loop
.bytes_display_end:
    mov w6, #34
    strb w6, [x15]
    add x15, x15, #1
    add x16, x14, #8
    sub x2, x15, x16
    str x2, [x14]
    mov x0, x14
    ret

# pl_println_bytes(Bytes*).
.balign 4
.global pl_println_bytes
pl_println_bytes:
    mov x9, x0
    ldr x10, [x9]
    lsl x11, x10, #2
    add x11, x11, #3
    add x11, x11, #8
    add x11, x11, #15
    and x11, x11, #-16
    movz x12, #0x0100, lsl #16
    ldr x13, [x12]
    add x14, x13, x11
    ldr x15, [x12, #8]
    cmp x14, x15
    b.hi .bytes_oom
    str x14, [x12]
    mov x14, x13
    add x15, x14, #8
    mov w16, #98
    strb w16, [x15]
    mov w16, #34
    strb w16, [x15, #1]
    add x15, x15, #2
    mov x17, #0
.bytes_print_loop:
    cmp x17, x10
    b.hs .bytes_print_end
    add x6, x9, #8
    ldrb w7, [x6, x17]
    cmp w7, #0x20
    b.lo .bytes_print_escape
    cmp w7, #0x7e
    b.hi .bytes_print_escape
    cmp w7, #34
    b.eq .bytes_print_quote
    cmp w7, #92
    b.eq .bytes_print_slash
    strb w7, [x15]
    add x15, x15, #1
    b .bytes_print_next
.bytes_print_slash:
    mov w6, #92
    strb w6, [x15]
    strb w6, [x15, #1]
    add x15, x15, #2
    b .bytes_print_next
.bytes_print_quote:
    mov w6, #92
    strb w6, [x15]
    mov w6, #34
    strb w6, [x15, #1]
    add x15, x15, #2
    b .bytes_print_next
.bytes_print_escape:
    mov w6, #92
    strb w6, [x15]
    mov w6, #120
    strb w6, [x15, #1]
    lsr w6, w7, #4
    cmp w6, #10
    b.lo .bytes_print_high_digit
    add w6, w6, #87
    b .bytes_print_high_store
.bytes_print_high_digit:
    add w6, w6, #48
.bytes_print_high_store:
    strb w6, [x15, #2]
    and w7, w7, #0xF
    cmp w7, #10
    b.lo .bytes_print_low_digit
    add w7, w7, #87
    b .bytes_print_low_store
.bytes_print_low_digit:
    add w7, w7, #48
.bytes_print_low_store:
    strb w7, [x15, #3]
    add x15, x15, #4
.bytes_print_next:
    add x17, x17, #1
    b .bytes_print_loop
.bytes_print_end:
    mov w6, #34
    strb w6, [x15]
    add x15, x15, #1
    add x1, x14, #8
    sub x2, x15, x1
    mov x0, #1
    mov x8, #64
    svc #0
    mov w6, #10
    strb w6, [sp, #-16]
    sub x1, sp, #16
    mov x2, #1
    mov x0, #1
    mov x8, #64
    svc #0
    ret
.bytes_oom:
    mov x0, #1
    mov x8, #93
    svc #0

.balign 4
.bytes_get_msg:
    .ascii "bytes_get: index out of range"
.balign 4
.bytes_slice_msg:
    .ascii "bytes_slice: range is invalid"
.balign 4
.bytes_patch_msg:
    .ascii "bytes_patch: range is invalid"
.balign 4
.bytes_utf8_msg:
    .ascii "bytes_to_str: invalid UTF-8"


# pl_read_file(Str* path) -> Str* (or Bytes*; the layout is the same).
.balign 4
.global pl_read_file
pl_read_file:
    sub sp, sp, #128
    str x30, [sp, #40]
    mov x9, x0
    ldr x10, [x9]
    add x11, x10, #1
    add x11, x11, #15
    and x11, x11, #-16
    movz x12, #0x0100, lsl #16
    ldr x13, [x12]
    add x14, x13, x11
    ldr x15, [x12, #8]
    cmp x14, x15
    b.hi .fs_oom_a
    str x14, [x12]
    str x13, [sp, #48]
    str x11, [sp, #56]
    add x9, x9, #8
    mov x14, x13
    mov x15, x10
.fs_read_path_copy:
    cbz x15, .fs_read_path_done
    ldrb w16, [x9], #1
    strb w16, [x14], #1
    sub x15, x15, #1
    b .fs_read_path_copy
.fs_read_path_done:
    strb wzr, [x13, x10]
    mov x0, #-100
    mov x1, x13
    mov x2, #0
    mov x3, #0
    mov x8, #56
    svc #0
    cmp x0, #0
    b.lt .fs_read_err
    str x0, [sp, #0]
    ldr x0, [sp, #48]
    ldr x1, [sp, #56]
    bl .Lnew_free_a
    ldr x30, [sp, #40]
    ldr x0, [sp, #0]
    mov x1, #0
    mov x2, #2
    mov x8, #62
    svc #0
    cmp x0, #0
    b.lt .fs_read_err
    str x0, [sp, #8]
    movz x10, #0x0100, lsl #16
    ldr x11, [x10, #8]
    movz x12, #0x80e0
    add x13, x10, x12
    ldr x12, [x13]
    sub x12, x11, x12
    cmp x0, x12
    b.hi .fs_oom_a
    cbnz x0, .fs_read_mmap
    movz x10, #0x0100, lsl #16
    ldr x11, [x10]
    add x12, x11, #16
    ldr x13, [x10, #8]
    cmp x12, x13
    b.hi .fs_oom_a
    str x12, [x10]
    str xzr, [x11]
    str x11, [sp, #16]
    b .fs_read_close_ret
.fs_read_mmap:
    mov x9, x0
    add x11, x9, #4095
    and x11, x11, #-4096
    str x11, [sp, #24]
    add x12, x11, #4096
    str x12, [sp, #32]
    mov x0, #0
    mov x1, x12
    mov x2, #3
    mov x3, #0x22
    mov x4, #-1
    mov x5, #0
    mov x8, #222
    svc #0
    cmp x0, #0
    b.lt .fs_read_err
    str x0, [sp, #16]
    add x0, x0, #4096
    ldr x1, [sp, #24]
    mov x2, #1
    mov x3, #0x12
    ldr x4, [sp, #0]
    mov x5, #0
    mov x8, #222
    svc #0
    cmp x0, #0
    b.lt .fs_read_err
    ldr x9, [sp, #8]
    ldr x10, [sp, #16]
    str x9, [x10, #0xff8]
    add x10, x10, #0xff8
    str x10, [sp, #16]
.fs_read_close_ret:
    ldr x0, [sp, #0]
    mov x8, #57
    svc #0
    ldr x0, [sp, #16]
    ldr x30, [sp, #40]
    add sp, sp, #128
    ret
.fs_read_err:
    adr x1, .fs_read_msg
    mov x2, #27
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

# pl_read_stdin() -> Bytes*: reads fd 0 until EOF.
.balign 4
.global pl_read_stdin
pl_read_stdin:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    sub sp, sp, #64
    movz x0, #0x1, lsl #16
    add x0, x0, #8
    bl .Lalloc_a
    str x0, [sp]
    str xzr, [sp, #8]
    movz x9, #0x1, lsl #16
    str x9, [sp, #16]
.read_loop_a:
    ldr x1, [sp]
    add x1, x1, #8
    ldr x3, [sp, #8]
    add x1, x1, x3
    ldr x2, [sp, #16]
    sub x2, x2, x3
    cbnz x2, .read_syscall_a
    ldr x4, [sp, #16]
    lsl x4, x4, #1
    str x4, [sp, #24]
    add x0, x4, #8
    bl .Lalloc_a
    str x0, [sp, #32]
    ldr x1, [sp]
    add x1, x1, #8
    ldr x2, [sp, #8]
    add x0, x0, #8
.copy_loop_a:
    cbz x2, .copy_done_a
    ldrb w3, [x1], #1
    strb w3, [x0], #1
    sub x2, x2, #1
    b .copy_loop_a
.copy_done_a:
    ldr x0, [sp]
    ldr x1, [sp, #16]
    add x1, x1, #8
    bl .Lfree_a
    ldr x0, [sp, #32]
    str x0, [sp]
    ldr x1, [sp, #24]
    str x1, [sp, #16]
    b .read_loop_a
.read_syscall_a:
    mov x0, #0
    mov x8, #63
    svc #0
    cmn x0, #4
    b.eq .read_loop_a
    cmp x0, #0
    b.lt .read_error_a
    b.eq .read_done_a
    ldr x1, [sp, #8]
    add x1, x1, x0
    str x1, [sp, #8]
    b .read_loop_a
.read_done_a:
    ldr x0, [sp]
    ldr x1, [sp, #8]
    str x1, [x0]
    add sp, sp, #64
    ldp x29, x30, [sp], #16
    ret
.read_error_a:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_write_file(Str* path, Str* content).
.balign 4
.global pl_write_file
pl_write_file:
    sub sp, sp, #96
    str x1, [sp, #40]
    mov x9, x0
    ldr x10, [x9]
    add x11, x10, #1
    add x11, x11, #15
    and x11, x11, #-16
    movz x12, #0x0100, lsl #16
    ldr x13, [x12]
    add x14, x13, x11
    ldr x15, [x12, #8]
    cmp x14, x15
    b.hi .fs_oom_a
    str x14, [x12]
    add x9, x9, #8
    mov x14, x13
    mov x15, x10
.fs_write_path_copy:
    cbz x15, .fs_write_path_done
    ldrb w16, [x9], #1
    strb w16, [x14], #1
    sub x15, x15, #1
    b .fs_write_path_copy
.fs_write_path_done:
    strb wzr, [x13, x10]
    mov x0, #-100
    mov x1, x13
    mov x2, #577
    mov x3, #0x1a4
    mov x8, #56
    svc #0
    cmp x0, #0
    b.lt .fs_write_err
    str x0, [sp, #0]
    ldr x9, [sp, #40]
    ldr x10, [x9]
    str x10, [sp, #8]
    add x10, x9, #8
    str x10, [sp, #16]
.fs_write_loop:
    ldr x2, [sp, #8]
    cbz x2, .fs_write_done
    ldr x0, [sp, #0]
    ldr x1, [sp, #16]
    mov x8, #64
    svc #0
    cmp x0, #0
    b.le .fs_write_err
    ldr x1, [sp, #16]
    add x1, x1, x0
    str x1, [sp, #16]
    ldr x1, [sp, #8]
    sub x1, x1, x0
    str x1, [sp, #8]
    b .fs_write_loop
.fs_write_done:
    ldr x0, [sp, #0]
    mov x8, #57
    svc #0
    add sp, sp, #96
    ret
.fs_write_err:
    adr x1, .fs_write_msg
    mov x2, #29
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

# pl_file_exists(Str* path) -> Bool.
.balign 4
.global pl_file_exists
pl_file_exists:
    mov x9, x0
    ldr x10, [x9]
    add x11, x10, #1
    add x11, x11, #15
    and x11, x11, #-16
    movz x12, #0x0100, lsl #16
    ldr x13, [x12]
    add x14, x13, x11
    ldr x15, [x12, #8]
    cmp x14, x15
    b.hi .fs_oom_a
    str x14, [x12]
    add x9, x9, #8
    mov x14, x13
    mov x15, x10
.fs_exists_path_copy:
    cbz x15, .fs_exists_path_done
    ldrb w16, [x9], #1
    strb w16, [x14], #1
    sub x15, x15, #1
    b .fs_exists_path_copy
.fs_exists_path_done:
    strb wzr, [x13, x10]
    mov x0, #-100
    mov x1, x13
    mov x2, #0
    mov x3, #0
    mov x8, #48
    svc #0
    cmp x0, #0
    b.ne .fs_exists_no
    mov x0, #1
    ret
.fs_exists_no:
    mov x0, #0
    ret
.fs_oom_a:
    # Exit code 1 with no explanation is a dead end for the user: say what
    # happened. Every allocation failure in these stubs lands here, including
    # `read_file`/`read_stdin` of a value larger than the runtime heap.
    adr x1, .fs_oom_msg_a
    mov x2, #45
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

.balign 4
.fs_oom_msg_a:
    .ascii "out of memory: the runtime heap is exhausted\n"

.balign 4
.fs_read_msg:
    .ascii "read_file: cannot read file"
.balign 4
.fs_write_msg:
    .ascii "write_file: cannot write file"


# pl_env_get(Str* name) -> Str*; an empty string if the variable is not set.
.balign 4
.global pl_env_get
pl_env_get:
    mov x2, x0
    ldr x1, [x2]
    add x2, x2, #8
    movz x9, #0x0100, lsl #16
    add x10, x9, #0x8000
    ldr x3, [x10, #0x18]
.env_next_a:
    ldr x4, [x3]
    cbz x4, .env_missing_a
    mov x5, #0
.env_name_len_a:
    ldrb w6, [x4, x5]
    cbz w6, .env_next_entry_a
    cmp w6, #61
    b.eq .env_name_done_a
    add x5, x5, #1
    b .env_name_len_a
.env_name_done_a:
    cmp x5, x1
    b.ne .env_next_entry_a
    mov x6, #0
.env_cmp_a:
    cmp x6, x1
    b.hs .env_found_a
    ldrb w7, [x2, x6]
    ldrb w8, [x4, x6]
    cmp w7, w8
    b.ne .env_next_entry_a
    add x6, x6, #1
    b .env_cmp_a
.env_next_entry_a:
    add x3, x3, #8
    b .env_next_a
.env_found_a:
    add x7, x4, x5
    add x7, x7, #1
    mov x8, #0
.env_value_len_a:
    ldrb w9, [x7, x8]
    cbz w9, .env_value_done_a
    add x8, x8, #1
    b .env_value_len_a
.env_value_done_a:
    add x11, x8, #8
    add x11, x11, #15
    and x11, x11, #-16
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x12, x10, x11
    ldr x13, [x9, #8]
    cmp x12, x13
    b.hi .env_oom_a
    str x12, [x9]
    str x8, [x10]
    add x9, x10, #8
    mov x11, #0
.env_copy_a:
    cmp x11, x8
    b.hs .env_done_a
    ldrb w12, [x7, x11]
    strb w12, [x9, x11]
    add x11, x11, #1
    b .env_copy_a
.env_done_a:
    mov x0, x10
    ret
.env_missing_a:
    adr x0, .env_empty_a
    ret
.env_oom_a:
    mov x0, #1
    mov x8, #93
    svc #0
.balign 8
.env_empty_a:
    .quad 0


# pl_signal_handler(sig): message to stderr and exit(128+sig).
.balign 4
pl_signal_handler:
    mov x19, x0
    adr x1, .signal_msg_a
    mov x2, #13
    mov x0, #2
    mov x8, #64
    svc #0
    add x0, x19, #128
    mov x8, #93
    svc #0
.balign 4
.signal_msg_a:
    .ascii "fatal signal\n"

# pl_raise(i64 sig).
.balign 4
.global pl_raise
pl_raise:
    mov x19, x0
    mov x8, #172
    svc #0
    mov w0, w0
    mov w1, w19
    mov x8, #129
    svc #0
    ret


# pl_sleep(i64 millis).
.balign 4
.global pl_sleep
pl_sleep:
    sub sp, sp, #32
    mov x9, x0
    mov x10, #1000
    udiv x11, x9, x10
    msub x12, x11, x10, x9
    str x11, [sp]
    movz x13, #0x4240
    movk x13, #0xf, lsl #16
    mul x12, x12, x13
    str x12, [sp, #8]
    mov x0, sp
    mov x1, #0
    mov x8, #101
    svc #0
    add sp, sp, #32
    ret


# pl_str_starts(Str*, Str*) -> Bool.
.balign 4
.global pl_str_starts
pl_str_starts:
    ldr x9, [x0]
    ldr x10, [x1]
    cmp x10, x9
    b.hi .str_starts_no_a
    add x11, x0, #8
    add x12, x1, #8
    mov x13, #0
.str_starts_loop_a:
    cmp x13, x10
    b.hs .str_starts_yes_a
    ldrb w14, [x11, x13]
    ldrb w15, [x12, x13]
    cmp w14, w15
    b.ne .str_starts_no_a
    add x13, x13, #1
    b .str_starts_loop_a
.str_starts_yes_a:
    mov x0, #1
    ret
.str_starts_no_a:
    mov x0, #0
    ret

# pl_str_ends(Str*, Str*) -> Bool.
.balign 4
.global pl_str_ends
pl_str_ends:
    ldr x9, [x0]
    ldr x10, [x1]
    cmp x10, x9
    b.hi .str_ends_no_a
    sub x11, x9, x10
    add x11, x11, x0
    add x11, x11, #8
    add x12, x1, #8
    mov x13, #0
.str_ends_loop_a:
    cmp x13, x10
    b.hs .str_ends_yes_a
    ldrb w14, [x11, x13]
    ldrb w15, [x12, x13]
    cmp w14, w15
    b.ne .str_ends_no_a
    add x13, x13, #1
    b .str_ends_loop_a
.str_ends_yes_a:
    mov x0, #1
    ret
.str_ends_no_a:
    mov x0, #0
    ret

# pl_str_trim(Str*) -> Str*.
.balign 4
.global pl_str_trim
pl_str_trim:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    stp x29, x30, [sp, #-16]!
    mov x19, x0
    ldr x20, [x0]
    add x19, x19, #8
    mov x21, #0
    mov x22, #0
    mov x23, #0
.str_trim_scan_a:
    cmp x21, x20
    b.hs .str_trim_ready_a
    add x0, x19, x21
    sub x1, x20, x21
    bl .utf8_space_a
    cbnz x0, .str_trim_space_a
    cbnz x23, .str_trim_have_start_a
    mov x22, x21
.str_trim_have_start_a:
    ldrb w9, [x19, x21]
    mov x10, #1
    cmp w9, #0x80
    b.lo .str_trim_advance_a
    mov x10, #2
    cmp w9, #0xE0
    b.lo .str_trim_advance_a
    mov x10, #3
    cmp w9, #0xF0
    b.lo .str_trim_advance_a
    mov x10, #4
.str_trim_advance_a:
    add x21, x21, x10
    mov x23, x21
    b .str_trim_scan_a
.str_trim_space_a:
    add x21, x21, x0
    b .str_trim_scan_a
.str_trim_ready_a:
    sub x9, x23, x22
    add x10, x19, x22
    add x11, x9, #8
    add x11, x11, #15
    and x11, x11, #-16
    movz x12, #0x0100, lsl #16
    ldr x13, [x12]
    add x14, x13, x11
    ldr x15, [x12, #8]
    cmp x14, x15
    b.hi .str_oom_a
    str x14, [x12]
    str x9, [x13]
    add x14, x13, #8
    mov x11, #0
.str_trim_copy_a:
    cmp x11, x9
    b.hs .str_trim_done_a
    ldrb w12, [x10, x11]
    strb w12, [x14, x11]
    add x11, x11, #1
    b .str_trim_copy_a
.str_trim_done_a:
    mov x0, x13
    ldp x29, x30, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret

# .utf8_space_a(ptr, remaining) -> 1/2/3 or 0.
.utf8_space_a:
    cbz x1, .us_zero_a
    ldrb w9, [x0]
    cmp w9, #32
    b.eq .us_one_a
    cmp w9, #9
    b.lo .us_zero_a
    cmp w9, #13
    b.ls .us_one_a
    cmp w9, #0xC2
    b.ne .us_e1_a
    cmp x1, #2
    b.lo .us_zero_a
    ldrb w10, [x0, #1]
    cmp w10, #0x85
    b.eq .us_two_a
    cmp w10, #0xA0
    b.eq .us_two_a
    b .us_zero_a
.us_e1_a:
    cmp w9, #0xE1
    b.ne .us_e2_a
    cmp x1, #3
    b.lo .us_zero_a
    ldrb w10, [x0, #1]
    cmp w10, #0x9A
    b.ne .us_zero_a
    ldrb w10, [x0, #2]
    cmp w10, #0x80
    b.ne .us_zero_a
    mov x0, #3
    ret
.us_e2_a:
    cmp w9, #0xE2
    b.ne .us_e3_a
    cmp x1, #3
    b.lo .us_zero_a
    ldrb w10, [x0, #1]
    cmp w10, #0x80
    b.ne .us_e2_81_a
    ldrb w11, [x0, #2]
    cmp w11, #0x80
    b.lo .us_zero_a
    cmp w11, #0x8A
    b.ls .us_three_a
    cmp w11, #0xA8
    b.eq .us_three_a
    cmp w11, #0xA9
    b.eq .us_three_a
    cmp w11, #0xAF
    b.eq .us_three_a
    b .us_zero_a
.us_e2_81_a:
    cmp w10, #0x81
    b.ne .us_zero_a
    ldrb w11, [x0, #2]
    cmp w11, #0x9F
    b.ne .us_zero_a
.us_three_a:
    mov x0, #3
    ret
.us_e3_a:
    cmp w9, #0xE3
    b.ne .us_zero_a
    cmp x1, #3
    b.lo .us_zero_a
    ldrb w10, [x0, #1]
    cmp w10, #0x80
    b.ne .us_zero_a
    ldrb w10, [x0, #2]
    cmp w10, #0x80
    b.ne .us_zero_a
    mov x0, #3
    ret
.us_one_a:
    mov x0, #1
    ret
.us_two_a:
    mov x0, #2
    ret
.us_zero_a:
    mov x0, #0
    ret

.str_oom_a:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_parse_int(Str*) -> Int.
.balign 4
.global pl_parse_int
pl_parse_int:
    ldr x9, [x0]
    add x10, x0, #8
    mov x11, #0
    mov x12, #1
.parse_skip_leading_a:
    cmp x11, x9
    b.hs .parse_bad_a
    ldrb w13, [x10, x11]
    cmp w13, #32
    b.eq .parse_leading_space_a
    cmp w13, #9
    b.lo .parse_sign_a
    cmp w13, #13
    b.hi .parse_sign_a
.parse_leading_space_a:
    add x11, x11, #1
    b .parse_skip_leading_a
.parse_sign_a:
    cmp w13, #45
    b.ne .parse_plus_a
    mov x12, #-1
    add x11, x11, #1
    b .parse_digits_start_a
.parse_plus_a:
    cmp w13, #43
    b.ne .parse_digits_start_a
    add x11, x11, #1
.parse_digits_start_a:
    cmp x11, x9
    b.hs .parse_bad_a
    mov x13, #0
    mov x16, #10
.parse_digits_a:
    cmp x11, x9
    b.hs .parse_after_digits_a
    ldrb w14, [x10, x11]
    cmp w14, #48
    b.lo .parse_trailing_a
    cmp w14, #57
    b.hi .parse_trailing_a
    mul x13, x13, x16
    sub w14, w14, #48
    add x13, x13, x14
    add x11, x11, #1
    b .parse_digits_a
.parse_trailing_a:
    cmp x11, x9
    b.hs .parse_after_digits_a
    ldrb w14, [x10, x11]
    cmp w14, #32
    b.eq .parse_trailing_space_a
    cmp w14, #9
    b.lo .parse_bad_a
    cmp w14, #13
    b.hi .parse_bad_a
.parse_trailing_space_a:
    add x11, x11, #1
    b .parse_trailing_a
.parse_after_digits_a:
    cmp x12, #0
    b.gt .parse_done_a
    neg x13, x13
.parse_done_a:
    mov x0, x13
    ret
.parse_bad_a:
    adr x1, .parse_int_msg_a
    mov x2, #26
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0
.balign 4
.parse_int_msg_a:
    .ascii "parse_int: invalid number\n"


# pl_read_u32(Bytes*, i64 off) -> Int.
.balign 4
.global pl_read_u32
pl_read_u32:
    ldr x9, [x0]
    cmp x1, x9
    b.hi .bytes_range_err_a
    sub x10, x9, x1
    cmp x10, #4
    b.lo .bytes_range_err_a
    add x10, x0, #8
    ldr w0, [x10, x1]
    ret

# pl_read_u64(Bytes*, i64 off) -> Int.
.balign 4
.global pl_read_u64
pl_read_u64:
    ldr x9, [x0]
    cmp x1, x9
    b.hi .bytes_range_err_a
    sub x10, x9, x1
    cmp x10, #8
    b.lo .bytes_range_err_a
    add x10, x0, #8
    ldr x0, [x10, x1]
    ret

# pl_write_u32(Bytes*, i64 off, i64 value) -> Bytes*.
.balign 4
.global pl_write_u32
pl_write_u32:
    ldr x9, [x0]
    cmp x1, x9
    b.hi .bytes_range_err_a
    sub x10, x9, x1
    cmp x10, #4
    b.lo .bytes_range_err_a
    mov x11, x2
    mov x12, x1
    add x13, x9, #8
    add x13, x13, #15
    and x13, x13, #-16
    movz x15, #0x0100, lsl #16
    ldr x14, [x15]
    add x16, x14, x13
    ldr x17, [x15, #8]
    cmp x16, x17
    b.hi .str_oom_a
    str x16, [x15]
    str x9, [x14]
    add x16, x0, #8
    add x17, x14, #8
    mov x13, x9
.bytes_write32_copy:
    cbz x13, .bytes_write32_done
    ldrb w10, [x16], #1
    strb w10, [x17], #1
    sub x13, x13, #1
    b .bytes_write32_copy
.bytes_write32_done:
    add x13, x14, #8
    add x13, x13, x12
    str w11, [x13]
    mov x0, x14
    ret

# pl_write_u64(Bytes*, i64 off, i64 value) -> Bytes*.
.balign 4
.global pl_write_u64
pl_write_u64:
    ldr x9, [x0]
    cmp x1, x9
    b.hi .bytes_range_err_a
    sub x10, x9, x1
    cmp x10, #8
    b.lo .bytes_range_err_a
    mov x11, x2
    mov x12, x1
    add x13, x9, #8
    add x13, x13, #15
    and x13, x13, #-16
    movz x15, #0x0100, lsl #16
    ldr x14, [x15]
    add x16, x14, x13
    ldr x17, [x15, #8]
    cmp x16, x17
    b.hi .str_oom_a
    str x16, [x15]
    str x9, [x14]
    add x16, x0, #8
    add x17, x14, #8
    mov x13, x9
.bytes_write64_copy:
    cbz x13, .bytes_write64_done
    ldrb w10, [x16], #1
    strb w10, [x17], #1
    sub x13, x13, #1
    b .bytes_write64_copy
.bytes_write64_done:
    add x13, x14, #8
    add x13, x13, x12
    str x11, [x13]
    mov x0, x14
    ret
.bytes_range_err_a:
    adr x1, .bytes_range_msg_a
    mov x2, #30
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0
.balign 4
.bytes_range_msg_a:
    .ascii "bytes: range is out of bounds\n"


# pl_elf_is_valid(Bytes*) -> Bool.
.balign 4
.global pl_elf_is_valid
pl_elf_is_valid:
    ldr x9, [x0]
    cmp x9, #4
    b.lo .elf_invalid_a
    ldrb w10, [x0, #8]
    cmp w10, #0x7f
    b.ne .elf_invalid_a
    ldrb w10, [x0, #9]
    cmp w10, #69
    b.ne .elf_invalid_a
    ldrb w10, [x0, #10]
    cmp w10, #76
    b.ne .elf_invalid_a
    ldrb w10, [x0, #11]
    cmp w10, #70
    b.ne .elf_invalid_a
    mov x0, #1
    ret
.elf_invalid_a:
    mov x0, #0
    ret


# pl_elf_section(Bytes* data, Str* name) -> *[found, offset, size, addr].
.balign 4
.global pl_elf_section
pl_elf_section:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    stp x25, x26, [sp, #-16]!
    stp x27, x28, [sp, #-16]!
    sub sp, sp, #32
    mov x19, x0
    add x20, x1, #8
    ldr x21, [x1]
    ldr x9, [x0]
    mov x14, x9
    cmp x9, #64
    b.lo .elf_section_not_found_a
    add x19, x0, #8
    ldrb w10, [x19]
    cmp w10, #0x7f
    b.ne .elf_section_not_found_a
    ldrb w10, [x19, #1]
    cmp w10, #69
    b.ne .elf_section_not_found_a
    ldrb w10, [x19, #2]
    cmp w10, #76
    b.ne .elf_section_not_found_a
    ldrb w10, [x19, #3]
    cmp w10, #70
    b.ne .elf_section_not_found_a
    ldrb w10, [x19, #4]
    cmp w10, #2
    b.ne .elf_section_not_found_a
    ldrb w10, [x19, #5]
    cmp w10, #1
    b.ne .elf_section_not_found_a
    ldr x22, [x19, #0x28]
    ldrh w24, [x19, #0x3a]
    cmp w24, #64
    b.lo .elf_section_not_found_a
    ldrh w25, [x19, #0x3c]
    cbz x25, .elf_section_not_found_a
    ldrh w26, [x19, #0x3e]
    cmp x26, x25
    b.hs .elf_section_not_found_a
    mul x9, x25, x24
    add x9, x9, x22
    cmp x9, x14
    b.hi .elf_section_not_found_a
    mul x9, x26, x24
    add x9, x9, x22
    add x10, x9, #64
    cmp x10, x14
    b.hi .elf_section_not_found_a
    add x9, x19, x9
    ldr x27, [x9, #24]
    ldr x28, [x9, #32]
    add x10, x27, x28
    cmp x10, x14
    b.hi .elf_section_not_found_a
    mov x23, #0
.elf_section_loop_a:
    cmp x23, x25
    b.hs .elf_section_not_found_a
    mul x9, x23, x24
    add x9, x9, x22
    add x9, x19, x9
    str x9, [sp, #8]
    ldr w10, [x9]
    cmp x10, x28
    b.hs .elf_section_next_a
    add x10, x10, x27
    cmp x10, x14
    b.hs .elf_section_next_a
    add x10, x19, x10
    mov x11, #0
.elf_section_cmp_a:
    cmp x11, x21
    b.hs .elf_section_name_done_a
    add x12, x10, x11
    sub x13, x12, x19
    cmp x13, x14
    b.hs .elf_section_next_a
    ldrb w12, [x10, x11]
    ldrb w13, [x20, x11]
    cmp w12, w13
    b.ne .elf_section_next_a
    add x11, x11, #1
    b .elf_section_cmp_a
.elf_section_name_done_a:
    add x12, x10, x11
    sub x13, x12, x19
    cmp x13, x14
    b.hs .elf_section_next_a
    ldrb w12, [x10, x11]
    cbnz w12, .elf_section_next_a
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, #32
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .elf_section_oom_a
    str x11, [x9]
    mov x9, #1
    str x9, [x10]
    ldr x9, [sp, #8]
    ldr x11, [x9, #24]
    str x11, [x10, #8]
    ldr x11, [x9, #32]
    str x11, [x10, #16]
    ldr x11, [x9, #16]
    str x11, [x10, #24]
    mov x0, x10
    b .elf_section_done_a
.elf_section_next_a:
    add x23, x23, #1
    b .elf_section_loop_a
.elf_section_not_found_a:
    adr x0, .elf_section_zero_a
.elf_section_done_a:
    add sp, sp, #32
    ldp x27, x28, [sp], #16
    ldp x25, x26, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret
.elf_section_oom_a:
    mov x0, #1
    mov x8, #93
    svc #0
.balign 8
.elf_section_zero_a:
    .quad 0, 0, 0, 0


# pl_str_slice(Str*, i64 start, i64 end) -> Str*.
.balign 4
.global pl_str_slice
pl_str_slice:
    ldr x9, [x0]
    cmp x1, x2
    b.hi .str_slice_err_a
    cmp x2, x9
    b.hi .str_slice_err_a
    cbz x1, .str_slice_start_ok_a
    add x10, x0, x1
    ldrb w10, [x10, #8]
    and w10, w10, #0xC0
    cmp w10, #0x80
    b.eq .str_slice_err_a
.str_slice_start_ok_a:
    cmp x2, x9
    b.eq .str_slice_end_ok_a
    add x10, x0, x2
    ldrb w10, [x10, #8]
    and w10, w10, #0xC0
    cmp w10, #0x80
    b.eq .str_slice_err_a
.str_slice_end_ok_a:
    sub x16, x2, x1
    mov x13, x0
    add x0, x16, #8
    add x0, x0, #15
    and x0, x0, #-16
    mov x15, x30
    bl .Lnew_alloc_a
    mov x30, x15
    mov x14, x0
    str x16, [x14]
    add x9, x13, #8
    add x9, x9, x1
    add x10, x14, #8
    mov x11, x16
.str_slice_copy_a:
    cbz x11, .str_slice_done_a
    ldrb w12, [x9], #1
    strb w12, [x10], #1
    sub x11, x11, #1
    b .str_slice_copy_a
.str_slice_done_a:
    mov x0, x14
    ret
.str_slice_err_a:
    adr x1, .str_slice_msg_a
    mov x2, #30
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0
.balign 4
.str_slice_msg_a:
    .ascii "slice: range is out of bounds\n"


# pl_str_replace(Str*, Str* from, Str* to) -> Str*.
.balign 4
.global pl_str_replace
pl_str_replace:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    stp x25, x26, [sp, #-16]!
    stp x27, x28, [sp, #-16]!
    sub sp, sp, #32
    str x0, [sp]
    mov x19, x0
    ldr x20, [x0]
    add x19, x19, #8
    mov x21, x1
    ldr x22, [x1]
    add x21, x21, #8
    mov x23, x2
    ldr x24, [x2]
    add x23, x23, #8
    cbz x22, .str_replace_empty_a
    cmp x20, x22
    b.lo .str_replace_return_a
    mov x25, #0
    mov x26, #0
.str_replace_count_a:
    sub x9, x20, x22
    cmp x26, x9
    b.hi .str_replace_count_done_a
    mov x10, #0
.str_replace_count_cmp_a:
    cmp x10, x22
    b.hs .str_replace_count_match_a
    add x11, x26, x10
    ldrb w12, [x19, x11]
    ldrb w13, [x21, x10]
    cmp w12, w13
    b.ne .str_replace_count_next_a
    add x10, x10, #1
    b .str_replace_count_cmp_a
.str_replace_count_match_a:
    add x25, x25, #1
    add x26, x26, x22
    b .str_replace_count_a
.str_replace_count_next_a:
    add x26, x26, #1
    b .str_replace_count_a
.str_replace_count_done_a:
    sub x9, x24, x22
    mul x9, x25, x9
    add x9, x9, x20
    str x9, [sp, #8]
    add x0, x9, #8
    add x0, x0, #15
    and x0, x0, #-16
    str x30, [sp, #16]
    bl .Lnew_alloc_a
    ldr x30, [sp, #16]
    mov x27, x0
    ldr x9, [sp, #8]
    str x9, [x27]
    add x28, x27, #8
    mov x26, #0
    mov x25, #0
.str_replace_copy_a:
    sub x9, x20, x22
    cmp x26, x9
    b.hi .str_replace_tail_a
    mov x10, #0
.str_replace_copy_cmp_a:
    cmp x10, x22
    b.hs .str_replace_copy_match_a
    add x11, x26, x10
    ldrb w12, [x19, x11]
    ldrb w13, [x21, x10]
    cmp w12, w13
    b.ne .str_replace_copy_next_a
    add x10, x10, #1
    b .str_replace_copy_cmp_a
.str_replace_copy_match_a:
    mov x11, x28
    sub x9, x26, x25
    cbz x9, .str_replace_copy_to_a
    add x10, x19, x25
.str_replace_copy_text_a:
    cbz x9, .str_replace_copy_text_done_a
    ldrb w12, [x10], #1
    strb w12, [x11], #1
    sub x9, x9, #1
    b .str_replace_copy_text_a
.str_replace_copy_text_done_a:
    mov x28, x11
.str_replace_copy_to_a:
    mov x11, x28
    mov x9, x24
    cbz x9, .str_replace_copy_to_done_a
    mov x10, x23
.str_replace_copy_to_loop_a:
    cbz x9, .str_replace_copy_to_done_a
    ldrb w12, [x10], #1
    strb w12, [x11], #1
    sub x9, x9, #1
    b .str_replace_copy_to_loop_a
.str_replace_copy_to_done_a:
    mov x28, x11
    add x26, x26, x22
    mov x25, x26
    b .str_replace_copy_a
.str_replace_copy_next_a:
    add x26, x26, #1
    b .str_replace_copy_a
.str_replace_tail_a:
    sub x9, x20, x25
    add x10, x19, x25
    mov x11, x28
.str_replace_tail_loop_a:
    cbz x9, .str_replace_tail_done_a
    ldrb w12, [x10], #1
    strb w12, [x11], #1
    sub x9, x9, #1
    b .str_replace_tail_loop_a
.str_replace_tail_done_a:
    mov x0, x27
    b .str_replace_done_a
.str_replace_empty_a:
    mov x25, #0
    mov x26, #0
.str_replace_empty_count_a:
    cmp x26, x20
    b.hs .str_replace_empty_count_done_a
    ldrb w9, [x19, x26]
    mov x10, #1
    cmp w9, #0x80
    b.lo .str_replace_empty_count_advance_a
    mov x10, #2
    cmp w9, #0xE0
    b.lo .str_replace_empty_count_advance_a
    mov x10, #3
    cmp w9, #0xF0
    b.lo .str_replace_empty_count_advance_a
    mov x10, #4
.str_replace_empty_count_advance_a:
    add x26, x26, x10
    add x25, x25, #1
    b .str_replace_empty_count_a
.str_replace_empty_count_done_a:
    add x9, x25, #1
    mul x9, x9, x24
    add x9, x9, x20
    add x10, x9, #8
    add x10, x10, #15
    and x10, x10, #-16
    movz x11, #0x0100, lsl #16
    ldr x27, [x11]
    add x12, x27, x10
    ldr x13, [x11, #8]
    cmp x12, x13
    b.hi .str_oom_a
    str x12, [x11]
    str x9, [x27]
    add x28, x27, #8
    mov x10, x23
    mov x11, x28
    mov x9, x24
.str_replace_empty_to_a:
    cbz x9, .str_replace_empty_to_done_a
    ldrb w12, [x10], #1
    strb w12, [x11], #1
    sub x9, x9, #1
    b .str_replace_empty_to_a
.str_replace_empty_to_done_a:
    mov x28, x11
    mov x26, #0
.str_replace_empty_loop_a:
    cmp x26, x20
    b.hs .str_replace_empty_done_a
    ldrb w9, [x19, x26]
    mov x10, #1
    cmp w9, #0x80
    b.lo .str_replace_empty_copy_a
    mov x10, #2
    cmp w9, #0xE0
    b.lo .str_replace_empty_copy_a
    mov x10, #3
    cmp w9, #0xF0
    b.lo .str_replace_empty_copy_a
    mov x10, #4
.str_replace_empty_copy_a:
    mov x15, x10
    add x12, x19, x26
    mov x13, x28
    mov x14, x15
.str_replace_empty_copy_loop_a:
    cbz x14, .str_replace_empty_copy_done_a
    ldrb w16, [x12], #1
    strb w16, [x13], #1
    sub x14, x14, #1
    b .str_replace_empty_copy_loop_a
.str_replace_empty_copy_done_a:
    mov x28, x13
    mov x10, x23
    mov x11, x28
    mov x9, x24
.str_replace_empty_to2_a:
    cbz x9, .str_replace_empty_to2_done_a
    ldrb w12, [x10], #1
    strb w12, [x11], #1
    sub x9, x9, #1
    b .str_replace_empty_to2_a
.str_replace_empty_to2_done_a:
    mov x28, x11
    add x26, x26, x15
    b .str_replace_empty_loop_a
.str_replace_empty_done_a:
    mov x0, x27
    b .str_replace_done_a
.str_replace_return_a:
    mov x0, x20
    add x0, x0, #8
    add x0, x0, #15
    and x0, x0, #-16
    str x30, [sp, #16]
    bl .Lnew_alloc_a
    ldr x30, [sp, #16]
    mov x27, x0
    str x20, [x27]
    add x10, x27, #8
    mov x11, x19
    mov x9, x20
.str_replace_return_copy_a:
    cbz x9, .str_replace_return_done_a
    ldrb w12, [x11], #1
    strb w12, [x10], #1
    sub x9, x9, #1
    b .str_replace_return_copy_a
.str_replace_return_done_a:
    mov x0, x27
.str_replace_done_a:
    add sp, sp, #32
    ldp x27, x28, [sp], #16
    ldp x25, x26, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret


# pl_parse_float(Str*) -> f64.
.balign 4
.global pl_parse_float
pl_parse_float:
    ldr x9, [x0]
    add x10, x0, #8
    mov x11, #0
    mov x15, #0
    mov x16, #1
.parsef_skip_leading_a:
    cmp x11, x9
    b.hs .parsef_err_a
    ldrb w6, [x10, x11]
    cmp w6, #32
    b.eq .parsef_leading_space_a
    cmp w6, #9
    b.lo .parsef_sign_a
    cmp w6, #13
    b.hi .parsef_sign_a
.parsef_leading_space_a:
    add x11, x11, #1
    b .parsef_skip_leading_a
.parsef_sign_a:
    mov x12, #1
    cmp w6, #45
    b.ne .parsef_plus_a
    mov x12, #-1
    add x11, x11, #1
    b .parsef_digits_a
.parsef_plus_a:
    cmp w6, #43
    b.ne .parsef_digits_a
    add x11, x11, #1
.parsef_digits_a:
    mov x13, #0
    mov x14, #0
    mov x17, #0
.parsef_int_loop_a:
    cmp x11, x9
    b.hs .parsef_after_int_a
    ldrb w7, [x10, x11]
    cmp w7, #48
    b.lo .parsef_after_int_a
    cmp w7, #57
    b.hi .parsef_after_int_a
    mov x6, #10
    mul x13, x13, x6
    sub w7, w7, #48
    add x13, x13, x7
    add x17, x17, #1
    add x11, x11, #1
    b .parsef_int_loop_a
.parsef_after_int_a:
    cmp x11, x9
    b.hs .parsef_check_digits_a
    ldrb w6, [x10, x11]
    cmp w6, #46
    b.ne .parsef_check_exp_a
    add x11, x11, #1
.parsef_frac_loop_a:
    cmp x11, x9
    b.hs .parsef_check_digits_a
    ldrb w7, [x10, x11]
    cmp w7, #48
    b.lo .parsef_check_digits_a
    cmp w7, #57
    b.hi .parsef_check_digits_a
    mov x6, #10
    mul x13, x13, x6
    sub w7, w7, #48
    add x13, x13, x7
    add x14, x14, #1
    add x17, x17, #1
    add x11, x11, #1
    b .parsef_frac_loop_a
.parsef_check_digits_a:
    cbz x17, .parsef_err_a
.parsef_check_exp_a:
    cmp x11, x9
    b.hs .parsef_trailing_a
    ldrb w6, [x10, x11]
    cmp w6, #101
    b.eq .parsef_exp_a
    cmp w6, #69
    b.ne .parsef_trailing_a
.parsef_exp_a:
    add x11, x11, #1
    mov x16, #1
    cmp x11, x9
    b.hs .parsef_err_a
    ldrb w6, [x10, x11]
    cmp w6, #45
    b.ne .parsef_exp_plus_a
    mov x16, #-1
    add x11, x11, #1
    b .parsef_exp_digits_a
.parsef_exp_plus_a:
    cmp w6, #43
    b.ne .parsef_exp_digits_a
    add x11, x11, #1
.parsef_exp_digits_a:
    mov x15, #0
    mov x6, #0
.parsef_exp_loop_a:
    cmp x11, x9
    b.hs .parsef_exp_done_a
    ldrb w7, [x10, x11]
    cmp w7, #48
    b.lo .parsef_exp_done_a
    cmp w7, #57
    b.hi .parsef_exp_done_a
    mov x5, #10
    mul x15, x15, x5
    sub w7, w7, #48
    add x15, x15, x7
    add x6, x6, #1
    add x11, x11, #1
    b .parsef_exp_loop_a
.parsef_exp_done_a:
    cbz x6, .parsef_err_a
.parsef_trailing_a:
    cmp x11, x9
    b.hs .parsef_convert_a
    ldrb w6, [x10, x11]
    cmp w6, #32
    b.eq .parsef_trailing_space_a
    cmp w6, #9
    b.lo .parsef_err_a
    cmp w6, #13
    b.hi .parsef_err_a
.parsef_trailing_space_a:
    add x11, x11, #1
    b .parsef_trailing_a
.parsef_convert_a:
    scvtf d0, x13
    cbz x14, .parsef_exp_apply_a
    ldr d1, .parsef_tenth_a
.parsef_frac_scale_a:
    fmul d0, d0, d1
    sub x14, x14, #1
    cbnz x14, .parsef_frac_scale_a
.parsef_exp_apply_a:
    cbz x15, .parsef_sign_apply_a
    cmp x16, #0
    b.lt .parsef_exp_negative_a
    ldr d1, .parsef_ten_a
.parsef_exp_positive_a:
    fmul d0, d0, d1
    sub x15, x15, #1
    cbnz x15, .parsef_exp_positive_a
    b .parsef_sign_apply_a
.parsef_exp_negative_a:
    ldr d1, .parsef_tenth_a
.parsef_exp_negative_loop_a:
    fmul d0, d0, d1
    sub x15, x15, #1
    cbnz x15, .parsef_exp_negative_loop_a
.parsef_sign_apply_a:
    cmp x12, #0
    b.gt .parsef_done_a
    fneg d0, d0
.parsef_done_a:
    ret
.parsef_err_a:
    adr x1, .parse_float_msg_a
    mov x2, #28
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0
.balign 8
.parsef_ten_a:
    .double 10.0
.parsef_tenth_a:
    .double 0.1
.balign 4
.parse_float_msg_a:
    .ascii "parse_float: invalid number\n"


# pl_fmt_fixed(f64 value, i64 digits) -> Str*.
.balign 4
.global pl_fmt_fixed
pl_fmt_fixed:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    stp x25, x26, [sp, #-16]!
    stp x27, x28, [sp, #-16]!
    sub sp, sp, #128
    mov x19, x0
    cmp x19, #0
    b.ge .fmtf_digits_nonneg_a
    mov x19, #0
.fmtf_digits_nonneg_a:
    cmp x19, #18
    b.le .fmtf_digits_ok_a
    mov x19, #18
.fmtf_digits_ok_a:
    str x19, [sp]
    ldr d1, .fmtf_one_a
    mov x9, x19
    cbz x9, .fmtf_scaled_a
    ldr d2, .fmtf_ten_a
.fmtf_scale_a:
    fmul d1, d1, d2
    sub x9, x9, #1
    cbnz x9, .fmtf_scale_a
.fmtf_scaled_a:
    fmul d0, d0, d1
    fcvtas x9, d0
    mov x20, #0
    cmp x9, #0
    b.ge .fmtf_positive_a
    mov x20, #1
    neg x9, x9
.fmtf_positive_a:
    str x20, [sp, #8]
    add x10, sp, #128
    mov x11, x10
    mov x12, #10
    cbnz x9, .fmtf_convert_a
    sub x11, x11, #1
    mov w13, #48
    strb w13, [x11]
    b .fmtf_digits_done_a
.fmtf_convert_a:
    udiv x13, x9, x12
    msub x14, x13, x12, x9
    add w14, w14, #48
    sub x11, x11, #1
    strb w14, [x11]
    mov x9, x13
    cbnz x9, .fmtf_convert_a
.fmtf_digits_done_a:
    sub x24, x10, x11
    str x11, [sp, #48]
    ldr x19, [sp]
    mov x21, x24
    cbz x19, .fmtf_no_pad_a
    add x9, x19, #1
    cmp x21, x9
    b.hs .fmtf_no_pad_a
    mov x21, x9
.fmtf_no_pad_a:
    str x21, [sp, #16]
    sub x22, x21, x19
    str x22, [sp, #24]
    add x26, x21, x20
    cbz x19, .fmtf_len_ready_a
    add x26, x26, #1
.fmtf_len_ready_a:
    str x26, [sp, #56]
    add x9, x26, #8
    add x9, x9, #15
    and x9, x9, #-16
    movz x10, #0x0100, lsl #16
    ldr x23, [x10]
    add x11, x23, x9
    ldr x12, [x10, #8]
    cmp x11, x12
    b.hi .str_oom_a
    str x11, [x10]
    str x26, [x23]
    add x28, x23, #8
    cbz x20, .fmtf_no_sign_a
    mov w10, #45
    strb w10, [x28]
    add x28, x28, #1
.fmtf_no_sign_a:
    mov x9, #0
.fmtf_output_loop_a:
    cmp x9, x21
    b.hs .fmtf_output_done_a
    cmp x9, x22
    b.ne .fmtf_no_dot_a
    cbz x19, .fmtf_no_dot_a
    mov w10, #46
    strb w10, [x28]
    add x28, x28, #1
.fmtf_no_dot_a:
    add x10, x9, x24
    sub x10, x10, x21
    cmp x10, #0
    b.lt .fmtf_zero_digit_a
    cmp x10, x24
    b.hs .fmtf_zero_digit_a
    ldr x11, [sp, #48]
    ldrb w12, [x11, x10]
    strb w12, [x28]
    b .fmtf_next_digit_a
.fmtf_zero_digit_a:
    mov w12, #48
    strb w12, [x28]
.fmtf_next_digit_a:
    add x28, x28, #1
    add x9, x9, #1
    b .fmtf_output_loop_a
.fmtf_output_done_a:
    sub x9, x28, x23
    sub x9, x9, #8
    str x9, [x23]
    mov x0, x23
    add sp, sp, #128
    ldp x27, x28, [sp], #16
    ldp x25, x26, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret
.balign 8
.fmtf_one_a:
    .double 1.0
.fmtf_ten_a:
    .double 10.0


# pl_str_split(Str*, Str* sep) -> [Str].
.balign 4
.global pl_str_split
pl_str_split:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    stp x25, x26, [sp, #-16]!
    stp x27, x28, [sp, #-16]!
    sub sp, sp, #32
    str x30, [sp, #24]
    mov x19, x0
    ldr x20, [x0]
    add x19, x19, #8
    mov x21, x1
    ldr x22, [x1]
    add x21, x21, #8
    cbz x22, .split_empty_sep_a
    mov x27, #0
    mov x24, #0
    cmp x20, x22
    b.lo .split_count_done_a
.split_count_a:
    sub x9, x20, x22
    cmp x24, x9
    b.hi .split_count_done_a
    mov x10, #0
.split_count_cmp_a:
    cmp x10, x22
    b.hs .split_count_match_a
    add x11, x24, x10
    ldrb w12, [x19, x11]
    ldrb w13, [x21, x10]
    cmp w12, w13
    b.ne .split_count_next_a
    add x10, x10, #1
    b .split_count_cmp_a
.split_count_match_a:
    add x27, x27, #1
    add x24, x24, x22
    b .split_count_a
.split_count_next_a:
    add x24, x24, #1
    b .split_count_a
.split_count_done_a:
    add x28, x27, #1
    add x9, x28, #1
    lsl x9, x9, #3
    add x9, x9, #15
    and x9, x9, #-16
    movz x10, #0x0100, lsl #16
    ldr x23, [x10]
    add x11, x23, x9
    ldr x12, [x10, #8]
    cmp x11, x12
    b.hi .split_oom_a
    str x11, [x10]
    str x28, [x23]
    mov x24, #0
    mov x25, #0
    mov x26, #0
    cmp x20, x22
    b.lo .split_final_a
.split_scan_a:
    sub x9, x20, x22
    cmp x24, x9
    b.hi .split_final_a
    mov x10, #0
.split_scan_cmp_a:
    cmp x10, x22
    b.hs .split_scan_match_a
    add x11, x24, x10
    ldrb w12, [x19, x11]
    ldrb w13, [x21, x10]
    cmp w12, w13
    b.ne .split_scan_next_a
    add x10, x10, #1
    b .split_scan_cmp_a
.split_scan_match_a:
    add x0, x19, x25
    sub x1, x24, x25
    bl .split_emit_a
    add x25, x24, x22
    mov x24, x25
    b .split_scan_a
.split_scan_next_a:
    add x24, x24, #1
    b .split_scan_a
.split_final_a:
    add x0, x19, x25
    sub x1, x20, x25
    bl .split_emit_a
    mov x0, x23
    ldr x30, [sp, #24]
    add sp, sp, #32
    ldp x27, x28, [sp], #16
    ldp x25, x26, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret
.split_empty_sep_a:
    mov x27, #0
    mov x24, #0
.split_empty_count_a:
    cmp x24, x20
    b.hs .split_empty_count_done_a
    ldrb w9, [x19, x24]
    mov x10, #1
    cmp w9, #0x80
    b.lo .split_empty_count_advance_a
    mov x10, #2
    cmp w9, #0xE0
    b.lo .split_empty_count_advance_a
    mov x10, #3
    cmp w9, #0xF0
    b.lo .split_empty_count_advance_a
    mov x10, #4
.split_empty_count_advance_a:
    add x24, x24, x10
    add x27, x27, #1
    b .split_empty_count_a
.split_empty_count_done_a:
    add x28, x27, #2
    add x9, x28, #1
    lsl x9, x9, #3
    add x9, x9, #15
    and x9, x9, #-16
    movz x10, #0x0100, lsl #16
    ldr x23, [x10]
    add x11, x23, x9
    ldr x12, [x10, #8]
    cmp x11, x12
    b.hi .split_oom_a
    str x11, [x10]
    str x28, [x23]
    mov x26, #0
    mov x0, x19
    mov x1, #0
    bl .split_emit_a
    mov x24, #0
.split_empty_loop_a:
    cmp x24, x20
    b.hs .split_empty_final_a
    ldrb w9, [x19, x24]
    mov x25, #1
    cmp w9, #0x80
    b.lo .split_empty_copy_a
    mov x25, #2
    cmp w9, #0xE0
    b.lo .split_empty_copy_a
    mov x25, #3
    cmp w9, #0xF0
    b.lo .split_empty_copy_a
    mov x25, #4
.split_empty_copy_a:
    add x0, x19, x24
    mov x1, x25
    bl .split_emit_a
    add x24, x24, x25
    b .split_empty_loop_a
.split_empty_final_a:
    mov x0, x19
    mov x1, #0
    bl .split_emit_a
    mov x0, x23
    ldr x30, [sp, #24]
    add sp, sp, #32
    ldp x27, x28, [sp], #16
    ldp x25, x26, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret
.split_emit_a:
    mov x9, x1
    add x10, x9, #8
    add x10, x10, #15
    and x10, x10, #-16
    movz x11, #0x0100, lsl #16
    ldr x12, [x11]
    add x13, x12, x10
    ldr x14, [x11, #8]
    cmp x13, x14
    b.hi .split_oom_a
    str x13, [x11]
    str x9, [x12]
    add x14, x12, #8
    mov x15, x0
    mov x16, x9
.split_emit_copy_a:
    cbz x16, .split_emit_done_a
    ldrb w17, [x15], #1
    strb w17, [x14], #1
    sub x16, x16, #1
    b .split_emit_copy_a
.split_emit_done_a:
    add x9, x23, #8
    str x12, [x9, x26, lsl #3]
    add x26, x26, #1
    ret
.split_oom_a:
    mov x0, #1
    mov x8, #93
    svc #0


# pl_str_split_whitespace(Str*) -> [Str].
.balign 4
.global pl_str_split_whitespace
pl_str_split_whitespace:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    stp x25, x26, [sp, #-16]!
    stp x27, x28, [sp, #-16]!
    sub sp, sp, #32
    str x30, [sp, #24]
    mov x19, x0
    ldr x20, [x0]
    add x19, x19, #8
    mov x27, #0
    mov x24, #0
    mov x28, #0
.sw_count_a:
    cmp x24, x20
    b.hs .sw_count_done_a
    add x0, x19, x24
    sub x1, x20, x24
    bl .utf8_space_a
    cbnz x0, .sw_count_space_a
    cbnz x28, .sw_count_content_a
    add x27, x27, #1
    mov x28, #1
.sw_count_content_a:
    ldrb w9, [x19, x24]
    mov x10, #1
    cmp w9, #0x80
    b.lo .sw_count_advance_a
    mov x10, #2
    cmp w9, #0xE0
    b.lo .sw_count_advance_a
    mov x10, #3
    cmp w9, #0xF0
    b.lo .sw_count_advance_a
    mov x10, #4
.sw_count_advance_a:
    add x24, x24, x10
    b .sw_count_a
.sw_count_space_a:
    mov x28, #0
    add x24, x24, x0
    b .sw_count_a
.sw_count_done_a:
    add x9, x27, #1
    lsl x9, x9, #3
    add x9, x9, #15
    and x9, x9, #-16
    movz x10, #0x0100, lsl #16
    ldr x23, [x10]
    add x11, x23, x9
    ldr x12, [x10, #8]
    cmp x11, x12
    b.hi .split_oom_a
    str x11, [x10]
    str x27, [x23]
    mov x24, #0
    mov x26, #0
.sw_emit_loop_a:
    cmp x24, x20
    b.hs .sw_done_a
.sw_skip_a:
    cmp x24, x20
    b.hs .sw_done_a
    add x0, x19, x24
    sub x1, x20, x24
    bl .utf8_space_a
    cbz x0, .sw_word_start_a
    add x24, x24, x0
    b .sw_skip_a
.sw_word_start_a:
    mov x25, x24
.sw_find_end_a:
    cmp x24, x20
    b.hs .sw_emit_a
    add x0, x19, x24
    sub x1, x20, x24
    bl .utf8_space_a
    cbnz x0, .sw_emit_a
    ldrb w9, [x19, x24]
    mov x10, #1
    cmp w9, #0x80
    b.lo .sw_find_advance_a
    mov x10, #2
    cmp w9, #0xE0
    b.lo .sw_find_advance_a
    mov x10, #3
    cmp w9, #0xF0
    b.lo .sw_find_advance_a
    mov x10, #4
.sw_find_advance_a:
    add x24, x24, x10
    b .sw_find_end_a
.sw_emit_a:
    add x0, x19, x25
    sub x1, x24, x25
    bl .split_emit_a
    b .sw_emit_loop_a
.sw_done_a:
    mov x0, x23
    ldr x30, [sp, #24]
    add sp, sp, #32
    ldp x27, x28, [sp], #16
    ldp x25, x26, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret

# pl_spawn_begin() -> Task* [pid, fd].
.balign 4
.global pl_spawn_begin
pl_spawn_begin:
    stp x19, x20, [sp, #-16]!
    sub sp, sp, #64
    movz x13, #0x0100, lsl #16
    movz x15, #0x80c0
    add x13, x13, x15
    ldr x14, [x13]
    cbz x14, .spawn_err_a
    movz x15, #0x40, lsl #16
    movz x12, #0x0400, lsl #16
    sub x12, x12, #8
    add x13, x14, #8
.spawn_chunk_retry_a:
    ldr x9, [x13]
    cbz x9, .spawn_chunk_bump_a
    ldr x10, [x9]
    ldaxr x11, [x13]
    cmp x11, x9
    b.ne .spawn_chunk_retry_a
    stlxr w12, x10, [x13]
    cbnz w12, .spawn_chunk_retry_a
    str x9, [sp, #32]
    b .spawn_chunk_have_a
.spawn_chunk_bump_a:
    ldaxr x9, [x14]
    add x10, x9, x15
    cmp x10, x12
    b.hi .spawn_err_a
    stlxr w11, x10, [x14]
    cbnz w11, .spawn_chunk_bump_a
    add x10, x14, #32
    add x9, x10, x9
    str x9, [sp, #32]
.spawn_chunk_have_a:
    add x0, sp, #0
    mov x1, #0x80000
    mov x8, #59
    svc #0
    cmp x0, #0
    b.lt .spawn_err_a
    str x30, [sp, #48]
    mov x0, #16
    bl .Larena_alloc_a
    ldr x30, [sp, #48]
    str xzr, [x0]
    str x0, [sp, #40]
    mov x0, #0
    mov x1, #0
    mov x8, #19
    svc #0
    cmp x0, #0
    b.lt .spawn_err_a
    ldr x9, [sp, #40]
    str x0, [x9, #8]
    mov x0, #17
    mov x1, #0
    mov x2, #0
    mov x3, #0
    mov x4, #0
    mov x8, #220
    svc #0
    cmp x0, #0
    b.lt .spawn_err_a
    mov x19, x0
    movz x9, #0x0100, lsl #16
    movk x9, #0x80f0
    ldr x10, [x9]
    cmn x10, #1
    b.ne .spawn_slot_free_a
    movz x9, #0x0100, lsl #16
    movz x11, #0x80d0
    add x9, x9, x11
    ldr x10, [x9]
    cmp x10, #256
    b.hs .spawn_err_a
    add x11, x10, #1
    str x11, [x9]
    b .spawn_slot_index_a
.spawn_slot_free_a:
    movz x11, #0x0100, lsl #16
    movz x12, #0xc100
    add x11, x11, x12
    lsl x12, x10, #5
    add x12, x11, x12
    ldr x13, [x12]
    str x13, [x9]
.spawn_slot_index_a:
    lsl x11, x10, #5
    movz x12, #0x0100, lsl #16
    movz x13, #0xc100
    add x12, x12, x13
    add x20, x12, x11
    ldr x11, [sp, #32]
    str x11, [x20, #16]
    str x19, [x20]
    ldr x11, [sp, #40]
    str x11, [x20, #24]
    cbnz x19, .spawn_parent_a
    ldr x9, [sp, #32]
    movz x10, #0x0100, lsl #16
    str x9, [x10]
    movz x11, #0x80e0
    add x11, x10, x11
    str x9, [x11]
    movz x11, #0x80d8
    add x11, x10, x11
    str xzr, [x11]
    add x9, x9, #0x400000
    str x9, [x10, #8]
    ldr w0, [sp]
    mov x8, #57
    svc #0
    ldr w9, [sp, #4]
    str x9, [x20, #8]
    mov x0, x20
    add sp, sp, #64
    ldp x19, x20, [sp], #16
    ret
.spawn_parent_a:
    ldr w0, [sp, #4]
    mov x8, #57
    svc #0
    ldr w9, [sp]
    str x9, [x20, #8]
    mov x0, x20
    add sp, sp, #64
    ldp x19, x20, [sp], #16
    ret
.spawn_err_a:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_task_self(Task*): remember the current task in a per-process global.
.balign 4
.global pl_task_self
pl_task_self:
    movz x9, #0x0100, lsl #16
    movk x9, #0x80e8
    str x0, [x9]
    ret

# pl_task_return(Task*, i64 value, i64 kind).
.balign 4
.global pl_task_return
pl_task_return:
    stp x19, x20, [sp, #-16]!
    sub sp, sp, #32
    mov x19, x0
    mov x20, x1
    str x2, [sp, #8]
    ldr x9, [x19, #8]
    mov x0, x9
    add x1, sp, #8
    mov x2, #8
    mov x8, #64
    svc #0
    cmp x0, #8
    b.ne .task_return_fail_a
    ldr x9, [sp, #8]
    cbz x9, .task_return_close_a
    cmp x9, #2
    b.hi .task_return_string_a
    str x20, [sp]
    ldr x9, [x19, #8]
    mov x0, x9
    mov x1, sp
    mov x2, #8
    mov x8, #64
    svc #0
    cmp x0, #8
    b.ne .task_return_fail_a
    b .task_return_close_a
.task_return_string_a:
    str x20, [sp]
    ldr x9, [x19, #8]
    mov x0, x9
    mov x1, sp
    mov x2, #8
    mov x8, #64
    svc #0
    cmp x0, #8
    b.ne .task_return_fail_a
.task_return_close_a:
    ldr x0, [x19, #8]
    mov x8, #57
    svc #0
    mov x0, #0
    mov x8, #93
    svc #0
.task_return_fail_a:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_task_await(Task*) -> i64.
.balign 4
.global pl_task_await
pl_task_await:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    sub sp, sp, #96
    str x30, [sp, #88]
    mov x19, x0
    ldr x20, [x19, #8]
    mov x0, x20
    add x1, sp, #0
    mov x2, #8
    bl .task_read_exact_a
    ldr x9, [sp]
    cbz x9, .task_await_unit_a
    cmp x9, #2
    b.hi .task_await_string_a
    mov x0, x20
    add x1, sp, #8
    mov x2, #8
    bl .task_read_exact_a
    ldr x21, [sp, #8]
    b .task_await_finish_a
.task_await_unit_a:
    mov x21, #0
    b .task_await_finish_a
.task_await_string_a:
    mov x0, x20
    add x1, sp, #8
    mov x2, #8
    bl .task_read_exact_a
    ldr x21, [sp, #8]
.task_await_finish_a:
    mov x0, x20
    mov x8, #57
    svc #0
    ldr x9, [x19]
    cbz x9, .task_await_done_a
    mov x0, x9
    add x1, sp, #32
    mov x2, #0
    mov x3, #0
    mov x8, #260
    svc #0
.task_await_done_a:
    mov x0, x21
    ldr x30, [sp, #88]
    add sp, sp, #96
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret
.task_read_exact_a:
    cbz x2, .task_read_done_a
.task_read_loop_a:
    mov x8, #63
    svc #0
    cmp x0, #0
    b.le .task_await_err_a
    add x1, x1, x0
    sub x2, x2, x0
    cbnz x2, .task_read_loop_a
.task_read_done_a:
    ret
.task_await_err_a:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_task_cancel(Task*): cooperative flag + short grace period, then SIGTERM.
.balign 4
.global pl_task_cancel
pl_task_cancel:
    stp x19, x20, [sp, #-16]!
    sub sp, sp, #64
    mov x19, x0
    ldr x9, [x19, #24]
    cbz x9, .task_cancel_kill_a
    mov x10, #1
    stlr x10, [x9]
    ldr x0, [x9, #8]
    cbz x0, .task_cancel_poll_start_a
    mov x10, #1
    str x10, [sp, #32]
    add x1, sp, #32
    mov x2, #8
    mov x8, #64
    svc #0
.task_cancel_poll_start_a:
    mov x20, #20
.task_cancel_poll_a:
    ldr x0, [x19]
    cbz x0, .task_cancel_close_a
    add x1, sp, #0
    mov x2, #1
    mov x3, #0
    mov x8, #260
    svc #0
    cmp x0, #0
    b.gt .task_cancel_close_a
    str xzr, [sp, #16]
    movz x10, #0xf, lsl #16
    movk x10, #0x4240
    str x10, [sp, #24]
    add x0, sp, #16
    mov x1, #0
    mov x8, #101
    svc #0
    sub x20, x20, #1
    cbnz x20, .task_cancel_poll_a
.task_cancel_kill_a:
    ldr x0, [x19]
    cbz x0, .task_cancel_close_a
    mov x1, #15
    mov x8, #129
    svc #0
    ldr x0, [x19]
    add x1, sp, #0
    mov x2, #0
    mov x3, #0
    mov x8, #260
    svc #0
.task_cancel_close_a:
    ldr x0, [x19, #8]
    mov x8, #57
    svc #0
    add sp, sp, #64
    ldp x19, x20, [sp], #16
    ret


# pl_task_release(Task*): return the heap chunk to the free list.
.balign 4
.global pl_task_release
pl_task_release:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    stp x19, x20, [sp, #-16]!
    mov x19, x0
    ldr x9, [x19, #16]
    cbz x9, .task_release_done_a
    movz x8, #0x0100, lsl #16
    movz x10, #0x80c0
    add x8, x8, x10
    ldr x8, [x8]
    cbz x8, .task_release_done_a
    add x8, x8, #8
.task_release_retry_a:
    ldr x10, [x8]
    str x10, [x9]
    ldaxr x11, [x8]
    cmp x11, x10
    b.ne .task_release_retry_a
    stlxr w12, x9, [x8]
    cbnz w12, .task_release_retry_a
.task_release_done_a:
    ldr x9, [x19, #24]
    cbz x9, .task_release_slot_a
    ldr x0, [x9, #8]
    cbz x0, .task_release_free_block_a
    mov x8, #57
    svc #0
.task_release_free_block_a:
    ldr x0, [x19, #24]
    mov x1, #16
    bl .Larena_free_a
.task_release_slot_a:
    movz x9, #0x0100, lsl #16
    movz x10, #0xc100
    add x9, x9, x10
    sub x10, x19, x9
    lsr x10, x10, #5
    movz x9, #0x0100, lsl #16
    movk x9, #0x80f0
    ldr x11, [x9]
    str x11, [x19]
    str x10, [x9]
    ldp x19, x20, [sp], #16
    ldp x29, x30, [sp], #16
    ret

# pl_heap_clone_str(Str*) -> Str* in the per-process heap.
.balign 4
.global pl_heap_clone_str
pl_heap_clone_str:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    stp x0, x1, [sp, #-16]!
    ldr x1, [x0]
    str x1, [sp, #-16]!
    add x0, x1, #8
    add x0, x0, #15
    and x0, x0, #-16
    bl .Lalloc_a
    mov x10, x0
    ldr x1, [sp], #16
    str x1, [x10]
    add x9, x10, #8
    ldr x0, [sp], #16
    add x0, x0, #8
    mov x2, x1
.heap_clone_loop_a:
    cbz x2, .heap_clone_done_a
    ldrb w3, [x0], #1
    strb w3, [x9], #1
    sub x2, x2, #1
    b .heap_clone_loop_a
.heap_clone_done_a:
    mov x0, x10
    ldp x29, x30, [sp], #16
    ret

# pl_arena_clone_str(Str*) -> Str* in the shared arena.
.balign 4
.global pl_arena_clone_str
pl_arena_clone_str:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    stp x0, x1, [sp, #-16]!
    ldr x1, [x0]
    str x1, [sp, #-16]!
    add x0, x1, #8
    add x0, x0, #15
    and x0, x0, #-16
    bl .Larena_alloc_a
    mov x10, x0
    ldr x1, [sp], #16
    str x1, [x10]
    add x9, x10, #8
    ldr x0, [sp], #16
    add x0, x0, #8
    mov x2, x1
.arena_clone_loop_a:
    cbz x2, .arena_clone_done_a
    ldrb w3, [x0], #1
    strb w3, [x9], #1
    sub x2, x2, #1
    b .arena_clone_loop_a
.arena_clone_done_a:
    mov x0, x10
    ldp x29, x30, [sp], #16
    ret

# pl_list_reverse(list) -> list.
.balign 4
.global pl_list_reverse
pl_list_reverse:
    ldr x9, [x0]
    add x10, x9, #1
    lsl x10, x10, #3
    add x10, x10, #15
    and x10, x10, #-16
    movz x11, #0x0100, lsl #16
    ldr x12, [x11]
    add x13, x12, x10
    ldr x14, [x11, #8]
    cmp x13, x14
    b.hi .list_oom_a
    str x13, [x11]
    mov x11, x12
    str x9, [x11]
    mov x13, #0
    add x15, x0, #8
.list_reverse_loop_a:
    cmp x13, x9
    b.hs .list_reverse_done_a
    sub x14, x9, x13
    sub x14, x14, #1
    ldr x12, [x15, x14, lsl #3]
    add x16, x11, #8
    str x12, [x16, x13, lsl #3]
    add x13, x13, #1
    b .list_reverse_loop_a
.list_reverse_done_a:
    mov x0, x11
    ret

# pl_list_take(list, n) -> list.
.balign 4
.global pl_list_take
pl_list_take:
    ldr x9, [x0]
    mov x10, x1
    cmp x10, #0
    b.ge .list_take_nonneg_a
    mov x10, #0
.list_take_nonneg_a:
    cmp x10, x9
    b.ls .list_take_ready_a
    mov x10, x9
.list_take_ready_a:
    add x11, x10, #1
    lsl x11, x11, #3
    add x11, x11, #15
    and x11, x11, #-16
    movz x12, #0x0100, lsl #16
    ldr x13, [x12]
    add x14, x13, x11
    ldr x15, [x12, #8]
    cmp x14, x15
    b.hi .list_oom_a
    str x14, [x12]
    str x10, [x13]
    add x14, x0, #8
    add x15, x13, #8
    mov x16, #0
.list_take_copy_a:
    cmp x16, x10
    b.hs .list_take_done_a
    ldr x17, [x14, x16, lsl #3]
    str x17, [x15, x16, lsl #3]
    add x16, x16, #1
    b .list_take_copy_a
.list_take_done_a:
    mov x0, x13
    ret

# pl_list_drop(list, n) -> list.
.balign 4
.global pl_list_drop
pl_list_drop:
    ldr x9, [x0]
    mov x10, x1
    cmp x10, #0
    b.ge .list_drop_nonneg_a
    mov x10, #0
.list_drop_nonneg_a:
    cmp x10, x9
    b.ls .list_drop_ready_a
    mov x10, x9
.list_drop_ready_a:
    sub x11, x9, x10
    add x12, x11, #1
    lsl x12, x12, #3
    add x12, x12, #15
    and x12, x12, #-16
    movz x13, #0x0100, lsl #16
    ldr x14, [x13]
    add x15, x14, x12
    ldr x16, [x13, #8]
    cmp x15, x16
    b.hi .list_oom_a
    str x15, [x13]
    str x11, [x14]
    add x15, x0, #8
    add x15, x15, x10, lsl #3
    add x16, x14, #8
    mov x17, #0
.list_drop_copy_a:
    cmp x17, x11
    b.hs .list_drop_done_a
    ldr x12, [x15, x17, lsl #3]
    str x12, [x16, x17, lsl #3]
    add x17, x17, #1
    b .list_drop_copy_a
.list_drop_done_a:
    mov x0, x14
    ret

# pl_list_push(list, value) -> list (old).
.balign 4
.global pl_list_push_old
pl_list_push_old:
    ldr x9, [x0]
    add x10, x9, #1
    add x11, x10, #1
    lsl x11, x11, #3
    add x11, x11, #15
    and x11, x11, #-16
    movz x12, #0x0100, lsl #16
    ldr x13, [x12]
    add x14, x13, x11
    ldr x15, [x12, #8]
    cmp x14, x15
    b.hi .list_oom_a
    str x14, [x12]
    str x10, [x13]
    add x14, x0, #8
    add x15, x13, #8
    mov x16, #0
.list_push_copy_a:
    cmp x16, x9
    b.hs .list_push_done_a
    ldr x17, [x14, x16, lsl #3]
    str x17, [x15, x16, lsl #3]
    add x16, x16, #1
    b .list_push_copy_a
.list_push_done_a:
    str x1, [x15, x16, lsl #3]
    mov x0, x13
    ret

# pl_list_range(start, end) -> list.
.balign 4
.global pl_list_range
pl_list_range:
    sub x9, x1, x0
    cmp x9, #0
    b.ge .list_range_positive_a
    mov x9, #0
.list_range_positive_a:
    add x10, x9, #1
    lsl x10, x10, #3
    add x10, x10, #15
    and x10, x10, #-16
    movz x11, #0x0100, lsl #16
    ldr x12, [x11]
    add x13, x12, x10
    ldr x14, [x11, #8]
    cmp x13, x14
    b.hi .list_oom_a
    str x13, [x11]
    str x9, [x12]
    mov x13, #0
.list_range_loop_a:
    cmp x13, x9
    b.hs .list_range_done_a
    add x14, x0, x13
    add x15, x12, #8
    str x14, [x15, x13, lsl #3]
    add x13, x13, #1
    b .list_range_loop_a
.list_range_done_a:
    mov x0, x12
    ret

# pl_list_sum_int(list) -> i64.
.balign 4
.global pl_list_sum_int
pl_list_sum_int:
    ldr x9, [x0]
    mov x10, #0
    mov x11, #0
.list_sum_int_loop_a:
    cmp x10, x9
    b.hs .list_sum_int_done_a
    add x12, x0, #8
    ldr x13, [x12, x10, lsl #3]
    add x11, x11, x13
    add x10, x10, #1
    b .list_sum_int_loop_a
.list_sum_int_done_a:
    mov x0, x11
    ret

# pl_list_sum_float(list) -> f64.
.balign 4
.global pl_list_sum_float
pl_list_sum_float:
    ldr x9, [x0]
    fmov d0, xzr
    mov x10, #0
.list_sum_float_loop_a:
    cmp x10, x9
    b.hs .list_sum_float_done_a
    add x12, x0, #8
    ldr d1, [x12, x10, lsl #3]
    fadd d0, d0, d1
    add x10, x10, #1
    b .list_sum_float_loop_a
.list_sum_float_done_a:
    ret

# pl_str_cmp(a, b) -> -1/0/1.
.balign 4
.global pl_str_cmp
pl_str_cmp:
    ldr x9, [x0]
    ldr x10, [x1]
    mov x11, #0
    add x12, x0, #8
    add x13, x1, #8
.list_str_cmp_loop_a:
    cmp x11, x9
    b.hs .list_str_cmp_a_end_a
    cmp x11, x10
    b.hs .list_str_cmp_greater_a
    ldrb w14, [x12, x11]
    ldrb w15, [x13, x11]
    cmp w14, w15
    b.lo .list_str_cmp_less_a
    b.hi .list_str_cmp_greater_a
    add x11, x11, #1
    b .list_str_cmp_loop_a
.list_str_cmp_a_end_a:
    cmp x11, x10
    b.lo .list_str_cmp_less_a
    mov x0, #0
    ret
.list_str_cmp_less_a:
    mov x0, #-1
    ret
.list_str_cmp_greater_a:
    mov x0, #1
    ret

# pl_str_chars(Str*) -> [Char].
.balign 4
.global pl_str_chars
pl_str_chars:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    mov x19, x0
    ldr x20, [x0]
    add x19, x19, #8
    add x21, x20, #1
    lsl x21, x21, #3
    add x21, x21, #15
    and x21, x21, #-16
    movz x22, #0x0100, lsl #16
    ldr x23, [x22]
    add x24, x23, x21
    ldr x9, [x22, #8]
    cmp x24, x9
    b.hi .list_oom_a
    str x24, [x22]
    add x24, x23, #8
    mov x21, #0
    mov x22, #0
.list_chars_loop_a:
    cmp x22, x20
    b.hs .list_chars_done_a
    add x12, x19, x22
    ldrb w9, [x12]
    cmp w9, #0x80
    b.lo .list_chars_one_a
    cmp w9, #0xE0
    b.lo .list_chars_two_a
    cmp w9, #0xF0
    b.lo .list_chars_three_a
    and w10, w9, #7
    lsl w10, w10, #18
    ldrb w11, [x12, #1]
    and w11, w11, #0x3F
    lsl w11, w11, #12
    orr w10, w10, w11
    ldrb w11, [x12, #2]
    and w11, w11, #0x3F
    lsl w11, w11, #6
    orr w10, w10, w11
    ldrb w11, [x12, #3]
    and w11, w11, #0x3F
    orr w10, w10, w11
    str x10, [x24, x21, lsl #3]
    add x21, x21, #1
    add x22, x22, #4
    b .list_chars_loop_a
.list_chars_three_a:
    and w10, w9, #0x0F
    lsl w10, w10, #12
    ldrb w11, [x12, #1]
    and w11, w11, #0x3F
    lsl w11, w11, #6
    orr w10, w10, w11
    ldrb w11, [x12, #2]
    and w11, w11, #0x3F
    orr w10, w10, w11
    str x10, [x24, x21, lsl #3]
    add x21, x21, #1
    add x22, x22, #3
    b .list_chars_loop_a
.list_chars_two_a:
    and w10, w9, #0x1F
    lsl w10, w10, #6
    ldrb w11, [x12, #1]
    and w11, w11, #0x3F
    orr w10, w10, w11
    str x10, [x24, x21, lsl #3]
    add x21, x21, #1
    add x22, x22, #2
    b .list_chars_loop_a
.list_chars_one_a:
    str x9, [x24, x21, lsl #3]
    add x21, x21, #1
    add x22, x22, #1
    b .list_chars_loop_a
.list_chars_done_a:
    str x21, [x23]
    mov x0, x23
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret


# pl_str_join([Str], Str*) -> Str*.
.balign 4
.global pl_str_join
pl_str_join:
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    stp x25, x26, [sp, #-16]!
    mov x19, x0
    mov x20, x1
    ldr x21, [x1]
    add x20, x20, #8
    ldr x22, [x19]
    mov x23, #0
    mov x24, #0
.str_join_size_a:
    cmp x24, x22
    b.hs .str_join_size_done_a
    add x9, x19, #8
    ldr x10, [x9, x24, lsl #3]
    ldr x11, [x10]
    add x23, x23, x11
    add x24, x24, #1
    b .str_join_size_a
.str_join_size_done_a:
    cbz x22, .str_join_alloc_a
    sub x9, x22, #1
    mul x9, x9, x21
    add x23, x23, x9
.str_join_alloc_a:
    add x10, x23, #8
    add x10, x10, #15
    and x10, x10, #-16
    movz x11, #0x0100, lsl #16
    ldr x24, [x11]
    add x12, x24, x10
    ldr x13, [x11, #8]
    cmp x12, x13
    b.hi .list_oom_a
    str x12, [x11]
    str x23, [x24]
    add x25, x24, #8
    mov x26, #0
.str_join_copy_a:
    cmp x26, x22
    b.hs .str_join_done_a
    cbz x26, .str_join_item_a
    mov x10, x20
    mov x11, x25
    mov x9, x21
.str_join_sep_a:
    cbz x9, .str_join_sep_done_a
    ldrb w12, [x10], #1
    strb w12, [x11], #1
    sub x9, x9, #1
    b .str_join_sep_a
.str_join_sep_done_a:
    mov x25, x11
.str_join_item_a:
    add x9, x19, #8
    ldr x10, [x9, x26, lsl #3]
    ldr x9, [x10]
    add x10, x10, #8
    mov x11, x25
.str_join_item_loop_a:
    cbz x9, .str_join_item_done_a
    ldrb w12, [x10], #1
    strb w12, [x11], #1
    sub x9, x9, #1
    b .str_join_item_loop_a
.str_join_item_done_a:
    mov x25, x11
    add x26, x26, #1
    b .str_join_copy_a
.str_join_done_a:
    mov x0, x24
    ldp x25, x26, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ret


# pl_str_find(Str*, start, byte) -> index or -1.
.balign 4
.global pl_str_find
pl_str_find:
    ldr x9, [x0]
    mov x12, x0
    mov x0, #-1
    cmp x1, #0
    b.lt .str_find_done_a
    cmp x1, x9
    b.hs .str_find_done_a
    add x10, x12, #8
.str_find_loop_a:
    cmp x1, x9
    b.hs .str_find_done_a
    ldrb w11, [x10, x1]
    cmp w11, w2
    b.eq .str_find_found_a
    add x1, x1, #1
    b .str_find_loop_a
.str_find_found_a:
    mov x0, x1
.str_find_done_a:
    ret
    ret


# ---- TCP (Linux syscalls, IPv4) ----

# pl_tcp_listen(Str* "a.b.c.d:port") -> fd.
.balign 4
.global pl_tcp_listen
pl_tcp_listen:
    sub sp, sp, #64
    str xzr, [sp]
    str xzr, [sp, #8]
    mov w9, #2
    strh w9, [sp]
    ldr x1, [x0]
    add x2, x0, #8
    mov x3, #0
.tcp_listen_colon_a:
    cmp x3, x1
    b.hs .tcp_err_a
    ldrb w4, [x2, x3]
    cmp w4, #58
    b.eq .tcp_listen_host_a
    add x3, x3, #1
    b .tcp_listen_colon_a
.tcp_listen_host_a:
    cbz x3, .tcp_listen_port_a
    mov w10, #0
    mov w4, #0
    mov w5, #0
    mov x6, #0
.tcp_host_loop_a:
    cmp x6, x3
    b.hs .tcp_host_end_a
    ldrb w7, [x2, x6]
    cmp w7, #46
    b.eq .tcp_host_dot_a
    sub w7, w7, #48
    cmp w7, #9
    b.hi .tcp_err_a
    mov w9, #10
    mul w4, w4, w9
    add w4, w4, w7
    add x6, x6, #1
    b .tcp_host_loop_a
.tcp_host_dot_a:
    cmp w5, #3
    b.hs .tcp_err_a
    lsl w9, w5, #3
    lsl w4, w4, w9
    orr w10, w10, w4
    mov w4, #0
    add w5, w5, #1
    add x6, x6, #1
    b .tcp_host_loop_a
.tcp_host_end_a:
    cmp w5, #3
    b.ne .tcp_err_a
    lsl w4, w4, #24
    orr w10, w10, w4
    str w10, [sp, #4]
.tcp_listen_port_a:
    add x6, x3, #1
    mov w4, #0
.tcp_port_loop_a:
    cmp x6, x1
    b.hs .tcp_port_end_a
    ldrb w7, [x2, x6]
    sub w7, w7, #48
    cmp w7, #9
    b.hi .tcp_err_a
    mov w9, #10
    mul w4, w4, w9
    add w4, w4, w7
    mov w9, #65535
    cmp w4, w9
    b.hi .tcp_err_a
    add x6, x6, #1
    b .tcp_port_loop_a
.tcp_port_end_a:
    rev16 w4, w4
    strh w4, [sp, #2]
    mov x0, #2
    mov x1, #1
    mov x2, #0
    mov x8, #198
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    str x0, [sp, #16]
    mov w9, #1
    str w9, [sp, #24]
    mov x0, x0
    mov x1, #1
    mov x2, #2
    add x3, sp, #24
    mov x4, #4
    mov x8, #208
    svc #0
    ldr x0, [sp, #16]
    mov x1, sp
    mov x2, #16
    mov x8, #200
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    ldr x0, [sp, #16]
    mov x1, #128
    mov x8, #201
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    ldr x0, [sp, #16]
    add sp, sp, #64
    ret

# pl_tcp_wait(fd, events): shared epoll reactor + eventfd + cancel flag.
.balign 4
.global pl_tcp_wait
pl_tcp_wait:
.Ltcp_wait_a:
    movz x9, #0x0100, lsl #16
    movk x9, #0x80e8
    ldr x9, [x9]
    cbz x9, .tcp_wait_ok_a
    ldr x9, [x9, #24]
    cbz x9, .tcp_wait_ok_a
    ldr x10, [x9]
    cbnz x10, .tcp_wait_cancel_direct_a
    sub sp, sp, #128
    str x0, [sp]
    str x1, [sp, #8]
    str x9, [sp, #16]
    ldr x10, [x9, #8]
    str x10, [sp, #32]
    movz x9, #0x0100, lsl #16
    movk x9, #0xe100
    ldr x10, [x9]
    cbnz x10, .tcp_wait_have_epoll_a
    mov x0, #0
    mov x8, #20
    svc #0
    cmp x0, #0
    b.lt .tcp_wait_fallback_a
    mov x10, x0
    movz x9, #0x0100, lsl #16
    movk x9, #0xe100
    str x10, [x9]
    movk x9, #0xe108
    movn x11, #0
    str x11, [x9]
    ldr x2, [sp, #32]
    cbz x2, .tcp_wait_have_epoll_a
    mov x0, x10
    mov x1, #1
    add x3, sp, #96
    mov w4, #1
    str w4, [x3]
    str xzr, [x3, #4]
    mov x8, #21
    svc #0
    cmp x0, #0
    b.ge .tcp_wait_have_epoll_a
    ldr x9, [sp, #16]
    str xzr, [x9, #8]
    str xzr, [sp, #32]
.tcp_wait_have_epoll_a:
    movz x9, #0x0100, lsl #16
    movk x9, #0xe100
    ldr x10, [x9]
    str x10, [sp, #24]
    ldr w11, [sp, #8]
    str w11, [sp, #48]
    mov x12, #1
    str x12, [sp, #52]
    movz x9, #0x0100, lsl #16
    movk x9, #0xe108
    ldr x13, [x9]
    cmn x13, #1
    b.eq .tcp_wait_add_a
    mov x0, x10
    mov x1, #3
    ldr x2, [sp]
    add x3, sp, #48
    mov x8, #21
    svc #0
    cmp x0, #0
    b.ge .tcp_wait_registered_a
.tcp_wait_add_a:
    movz x9, #0x0100, lsl #16
    movk x9, #0xe108
    ldr x13, [x9]
    cmn x13, #1
    b.eq .tcp_wait_do_add_a
    ldr x0, [sp, #24]
    mov x1, #2
    mov x2, x13
    mov x3, #0
    mov x8, #21
    svc #0
.tcp_wait_do_add_a:
    ldr x0, [sp, #24]
    mov x1, #1
    ldr x2, [sp]
    add x3, sp, #48
    mov x8, #21
    svc #0
    cmp x0, #0
    b.lt .tcp_wait_fallback_a
.tcp_wait_registered_a:
    movz x9, #0x0100, lsl #16
    movk x9, #0xe108
    ldr x10, [sp]
    str x10, [x9]
    movk x9, #0xe110
    ldr w10, [sp, #8]
    str x10, [x9]
.tcp_wait_loop_a:
    ldr x9, [sp, #16]
    ldar x10, [x9]
    cbnz x10, .tcp_wait_cancel_a
    ldr x0, [sp, #24]
    add x1, sp, #64
    mov x2, #2
    mov x3, #1000
    ldr x9, [sp, #32]
    cbnz x9, .tcp_wait_timeout_a
    mov x3, #5
.tcp_wait_timeout_a:
    mov x4, #0
    mov x5, #8
    mov x8, #22
    svc #0
    cmp x0, #0
    b.gt .tcp_wait_ready_a
    b.lt .tcp_wait_check_a
    b .tcp_wait_loop_a
.tcp_wait_check_a:
    cmn x0, #4
    b.eq .tcp_wait_loop_a
    b .tcp_wait_ready_a
.tcp_wait_ready_a:
    ldr x9, [sp, #68]
    cbnz x9, .tcp_wait_return_a
    ldr x9, [sp, #16]
    ldr x10, [x9]
    cbnz x10, .tcp_wait_cancel_a
    b .tcp_wait_loop_a
.tcp_wait_return_a:
    add sp, sp, #128
.tcp_wait_ok_a:
    mov x0, #0
    ret
.tcp_wait_fallback_a:
    add sp, sp, #128
    mov x0, #0
    ret
.tcp_wait_cancel_a:
    add sp, sp, #128
.tcp_wait_cancel_direct_a:
    mov x0, #0
    mov x8, #93
    svc #0

# pl_tcp_accept(fd) -> stream fd.
.balign 4
.global pl_tcp_accept
pl_tcp_accept:
    sub sp, sp, #32
    str x30, [sp, #16]
    str x0, [sp]
    mov x1, #1
    bl .Ltcp_wait_a
    ldr x0, [sp]
    mov x1, #0
    mov x2, #0
    mov x8, #202
    svc #0
    ldr x30, [sp, #16]
    add sp, sp, #32
    cmp x0, #0
    b.lt .tcp_err_a
    ret

# pl_tcp_accept_opt(fd) -> fd or -1 on EAGAIN.
.balign 4
.global pl_tcp_accept_opt
pl_tcp_accept_opt:
    mov x1, #0
    mov x2, #0
    mov x8, #202
    svc #0
    cmp x0, #0
    b.ge .tcp_accept_opt_done_a
    cmp x0, #-11
    b.eq .tcp_accept_opt_none_a
    b .tcp_err_a
.tcp_accept_opt_none_a:
    mov x0, #-1
.tcp_accept_opt_done_a:
    ret

# .tcp_make_str_a(src=x1, len=x2) -> Str*.
.balign 4
.tcp_make_str_a:
    add x3, x2, #8
    add x3, x3, #15
    and x3, x3, #-16
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x3
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .tcp_oom_a
    str x11, [x9]
    str x2, [x10]
    add x4, x10, #8
    mov x5, x2
.tcp_copy_loop_a:
    cbz x5, .tcp_copy_done_a
    ldrb w6, [x1], #1
    strb w6, [x4], #1
    sub x5, x5, #1
    b .tcp_copy_loop_a
.tcp_copy_done_a:
    mov x0, x10
    ret
.tcp_oom_a:
    adr x1, .tcp_oom_msg_a
    mov x2, #20
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

# pl_tcp_read(fd) -> Str* (up to 4096 bytes).
.balign 4
.global pl_tcp_read
pl_tcp_read:
    sub sp, sp, #4096
    sub sp, sp, #64
    str x30, [sp, #4104]
    str x0, [sp, #4096]
    mov x1, #1
    bl .Ltcp_wait_a
    ldr x0, [sp, #4096]
    mov x1, sp
    mov x2, #4096
    mov x8, #63
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    mov x2, x0
    mov x1, sp
    bl .tcp_make_str_a
    ldr x30, [sp, #4104]
    add sp, sp, #4096
    add sp, sp, #64
    ret

# pl_tcp_read_opt(fd) -> Str* or 0 on EAGAIN.
.balign 4
.global pl_tcp_read_opt
pl_tcp_read_opt:
    sub sp, sp, #4096
    sub sp, sp, #64
    str x30, [sp, #4096]
    mov x1, sp
    mov x2, #4096
    mov x8, #63
    svc #0
    cmp x0, #0
    b.ge .tcp_read_opt_ok_a
    cmp x0, #-11
    b.eq .tcp_read_opt_none_a
    b .tcp_err_a
.tcp_read_opt_none_a:
    mov x0, #0
    add sp, sp, #4096
    add sp, sp, #64
    ret
.tcp_read_opt_ok_a:
    mov x2, x0
    mov x1, sp
    bl .tcp_make_str_a
    ldr x30, [sp, #4096]
    add sp, sp, #4096
    add sp, sp, #64
    ret

# pl_tcp_read_line(fd) -> Str* (up to '\n' or EOF).
.balign 4
.global pl_tcp_read_line
pl_tcp_read_line:
    sub sp, sp, #4096
    sub sp, sp, #64
    str x30, [sp, #4104]
    str x0, [sp, #4096]
    mov x10, #0
.tcp_line_loop_a:
    cmp x10, #4096
    b.hs .tcp_line_done_a
    str x10, [sp, #4112]
    ldr x0, [sp, #4096]
    mov x1, #1
    bl .Ltcp_wait_a
    ldr x10, [sp, #4112]
    ldr x0, [sp, #4096]
    add x1, sp, x10
    mov x2, #1
    mov x8, #63
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    b.eq .tcp_line_done_a
    ldrb w9, [sp, x10]
    add x10, x10, #1
    cmp w9, #10
    b.ne .tcp_line_loop_a
.tcp_line_done_a:
    mov x2, x10
    mov x1, sp
    bl .tcp_make_str_a
    ldr x30, [sp, #4104]
    add sp, sp, #4096
    add sp, sp, #64
    ret

# pl_tcp_write(fd, Str*).
.balign 4
.global pl_tcp_write
pl_tcp_write:
    sub sp, sp, #64
    str x30, [sp, #24]
    str x0, [sp]
    ldr x9, [x1]
    add x10, x1, #8
    str x10, [sp, #8]
    str x9, [sp, #16]
.tcp_write_loop_a:
    ldr x2, [sp, #16]
    cbz x2, .tcp_write_done_a
    ldr x0, [sp]
    mov x1, #4
    bl .Ltcp_wait_a
    ldr x0, [sp]
    ldr x1, [sp, #8]
    ldr x2, [sp, #16]
    mov x8, #64
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    ldr x9, [sp, #8]
    add x9, x9, x0
    str x9, [sp, #8]
    ldr x9, [sp, #16]
    sub x9, x9, x0
    str x9, [sp, #16]
    b .tcp_write_loop_a
.tcp_write_done_a:
    ldr x30, [sp, #24]
    add sp, sp, #64
    ret

# .tcp_append_num_a(w0=value, x1=dest) -> x1 advanced.
.balign 4
.tcp_append_num_a:
    sub sp, sp, #32
    mov w2, #10
    mov x3, #0
.tcp_num_div_a:
    udiv w4, w0, w2
    msub w5, w4, w2, w0
    add w5, w5, #48
    strb w5, [sp, x3]
    add x3, x3, #1
    mov w0, w4
    cbnz w0, .tcp_num_div_a
.tcp_num_write_a:
    sub x3, x3, #1
    ldrb w5, [sp, x3]
    strb w5, [x1], #1
    cbnz x3, .tcp_num_write_a
    add sp, sp, #32
    ret

# pl_tcp_local_addr(fd) -> Str* "a.b.c.d:port".
.balign 4
.global pl_tcp_local_addr
pl_tcp_local_addr:
    sub sp, sp, #128
    str x30, [sp, #24]
    mov x9, #16
    str x9, [sp, #16]
    mov x1, sp
    add x2, sp, #16
    mov x8, #204
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    add x1, sp, #32
    ldrb w0, [sp, #4]
    bl .tcp_append_num_a
    mov w9, #46
    strb w9, [x1], #1
    ldrb w0, [sp, #5]
    bl .tcp_append_num_a
    mov w9, #46
    strb w9, [x1], #1
    ldrb w0, [sp, #6]
    bl .tcp_append_num_a
    mov w9, #46
    strb w9, [x1], #1
    ldrb w0, [sp, #7]
    bl .tcp_append_num_a
    mov w9, #58
    strb w9, [x1], #1
    ldrb w0, [sp, #2]
    lsl w0, w0, #8
    ldrb w9, [sp, #3]
    orr w0, w0, w9
    bl .tcp_append_num_a
    add x2, x1, #0
    add x1, sp, #32
    sub x2, x2, x1
    bl .tcp_make_str_a
    ldr x30, [sp, #24]
    add sp, sp, #128
    ret

# pl_tcp_close(fd).
.balign 4
.global pl_tcp_close
pl_tcp_close:
    mov x8, #57
    svc #0
    mov x0, #0
    ret

# pl_tcp_nonblocking(fd, flag).
.balign 4
.global pl_tcp_nonblocking
pl_tcp_nonblocking:
    sub sp, sp, #32
    str x0, [sp]
    str x1, [sp, #8]
    mov x1, #3
    mov x8, #25
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    mov x2, x0
    ldr x9, [sp, #8]
    cbz x9, .tcp_nonblock_off_a
    orr x2, x2, #0x800
    b .tcp_nonblock_set_a
.tcp_nonblock_off_a:
    mov x9, #1
    lsl x9, x9, #11
    bic x2, x2, x9
.tcp_nonblock_set_a:
    ldr x0, [sp]
    mov x1, #4
    mov x8, #25
    svc #0
    cmp x0, #0
    b.lt .tcp_err_a
    add sp, sp, #32
    mov x0, #0
    ret

.tcp_err_a:
    adr x1, .tcp_err_msg_a
    mov x2, #21
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0
.tcp_err_msg_a:
    .ascii "tcp: syscall failed\n"
.tcp_oom_msg_a:
    .ascii "tcp: out of memory\n"


# ---- Shared memory primitives (fork-based tasks) ----

# pl_arena_alloc(size) -> shared ptr.
.balign 4
.global pl_arena_alloc
pl_arena_alloc:
.Larena_alloc_a:
    add x0, x0, #15
    and x0, x0, #-16
    mov x14, x0
    movz x9, #0x0100, lsl #16
    movz x10, #0x80c0
    add x9, x9, x10
    ldr x9, [x9]
    cbz x9, .shared_err_a
    add x12, x9, #16
.arena_lock_a:
    mov w10, #1
    ldaxr w11, [x12]
    cbnz w11, .arena_wait_a
    stxr w13, w10, [x12]
    cbnz w13, .arena_lock_a
    b .arena_locked_a
.arena_wait_a:
    clrex
    yield
    b .arena_lock_a
.arena_locked_a:
    add x13, x9, #24
    ldr x10, [x13]
    mov x11, #0
.arena_search_a:
    cbz x10, .arena_bump_a
    ldr x12, [x10, #8]
    cmp x12, x14
    b.lo .arena_next_a
    ldr x15, [x10]
    cbz x11, .arena_head_a
    str x15, [x11]
    b .arena_unlinked_a
.arena_head_a:
    str x15, [x13]
.arena_unlinked_a:
    add x15, x14, #16
    cmp x12, x15
    b.lo .arena_return_a
    add x15, x10, x14
    sub x12, x12, x14
    str x12, [x15, #8]
    ldr x12, [x13]
    str x12, [x15]
    str x15, [x13]
.arena_return_a:
    add x12, x9, #16
    stlr wzr, [x12]
    mov x0, x10
    ret
.arena_next_a:
    mov x11, x10
    ldr x10, [x10]
    b .arena_search_a
.arena_bump_a:
    ldr x10, [x9]
    add x11, x10, x14
    movz x12, #0x0400, lsl #16
    sub x12, x12, #8
    cmp x11, x12
    b.hi .arena_alloc_fail_a
    str x11, [x9]
    add x0, x9, #32
    add x0, x0, x10
    add x12, x9, #16
    stlr wzr, [x12]
    ret
.arena_alloc_fail_a:
    add x12, x9, #16
    stlr wzr, [x12]
    b .shared_err_a

# pl_arena_free(ptr, size): small free-list + top-rewind.
.balign 4
.global pl_arena_free
pl_arena_free:
.Larena_free_a:
    add x1, x1, #15
    and x1, x1, #-16
    movz x9, #0x0100, lsl #16
    movz x10, #0x80c0
    add x9, x9, x10
    ldr x9, [x9]
    cbz x9, .arena_free_done_a
    add x10, x9, #32
    cmp x0, x10
    b.lo .arena_free_done_a
    movz x10, #0x0400, lsl #16
    add x10, x9, x10
    cmp x0, x10
    b.hs .arena_free_done_a
    add x12, x9, #16
.arena_free_lock_a:
    mov w10, #1
    ldaxr w11, [x12]
    cbnz w11, .arena_free_wait_a
    stxr w13, w10, [x12]
    cbnz w13, .arena_free_lock_a
    b .arena_free_locked_a
.arena_free_wait_a:
    clrex
    yield
    b .arena_free_lock_a
.arena_free_locked_a:
    ldr x10, [x9]
    add x10, x10, x9
    add x10, x10, #32
    add x11, x0, x1
    cmp x11, x10
    b.ne .arena_free_push_a
.arena_free_rewind_a:
    sub x10, x0, x9
    sub x10, x10, #32
    str x10, [x9]
    add x13, x9, #24
    ldr x10, [x13]
    mov x11, #0
.arena_free_scan_a:
    cbz x10, .arena_free_unlock_a
    ldr x12, [x10, #8]
    add x14, x10, x12
    cmp x14, x0
    b.eq .arena_free_merge_a
    mov x11, x10
    ldr x10, [x10]
    b .arena_free_scan_a
.arena_free_merge_a:
    ldr x14, [x10]
    cbz x11, .arena_free_merge_head_a
    str x14, [x11]
    b .arena_free_merged_a
.arena_free_merge_head_a:
    str x14, [x13]
.arena_free_merged_a:
    mov x0, x10
    ldr x1, [x10, #8]
    b .arena_free_rewind_a
.arena_free_push_a:
    add x13, x9, #24
    ldr x10, [x13]
    str x10, [x0]
    str x1, [x0, #8]
    str x0, [x13]
.arena_free_unlock_a:
    add x12, x9, #16
    stlr wzr, [x12]
.arena_free_done_a:
    ret

# pl_shared_new(value) -> Shared*.
.balign 4
.global pl_shared_new
pl_shared_new:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    str x0, [sp, #-16]!
    mov x0, #16
    bl .Larena_alloc_a
    ldr x1, [sp], #16
    str x1, [x0]
    mov x9, #1
    str x9, [x0, #8]
    ldp x29, x30, [sp], #16
    ret

# pl_shared_get(Shared*) -> value.
.balign 4
.global pl_shared_get
pl_shared_get:
    ldr x0, [x0]
    ret

# pl_mutex_new(value) -> Mutex* [lock, value].
.balign 4
.global pl_mutex_new
pl_mutex_new:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    str x0, [sp, #-16]!
    mov x0, #24
    bl .Larena_alloc_a
    ldr x1, [sp], #16
    str xzr, [x0]
    str x1, [x0, #8]
    mov x9, #1
    str x9, [x0, #16]
    ldp x29, x30, [sp], #16
    ret

# pl_mutex_lock(Mutex*).
.balign 4
.global pl_mutex_lock
pl_mutex_lock:
.Lmutex_lock_a:
    mov w9, #1
.shared_lock_retry_a:
    ldaxr w10, [x0]
    cbnz w10, .shared_lock_wait_a
    stxr w11, w9, [x0]
    cbnz w11, .shared_lock_retry_a
    ret
.shared_lock_wait_a:
    clrex
    yield
    b .shared_lock_retry_a

# pl_mutex_unlock(Mutex*).
.balign 4
.global pl_mutex_unlock
pl_mutex_unlock:
.Lmutex_unlock_a:
    stlr wzr, [x0]
    ret

# pl_mutex_get(Mutex*) -> value.
.balign 4
.global pl_mutex_get
pl_mutex_get:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    str x0, [sp, #-16]!
    bl .Lmutex_lock_a
    ldr x0, [sp], #16
    ldr x1, [x0, #8]
    str x1, [sp, #-16]!
    bl .Lmutex_unlock_a
    ldr x0, [sp], #16
    ldp x29, x30, [sp], #16
    ret

# pl_mutex_set(Mutex*, value).
.balign 4
.global pl_mutex_set
pl_mutex_set:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    stp x0, x1, [sp, #-16]!
    bl .Lmutex_lock_a
    ldp x0, x1, [sp], #16
    str x1, [x0, #8]
    bl .Lmutex_unlock_a
    ldp x29, x30, [sp], #16
    ret

# pl_chan_new() -> Chan*.
.balign 4
.global pl_chan_new
pl_chan_new:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    mov x0, #560
    bl .Larena_alloc_a
    str xzr, [x0]
    str xzr, [x0, #8]
    str xzr, [x0, #16]
    mov x9, #64
    str x9, [x0, #24]
    mov x9, #1
    str x9, [x0, #544]
    ldp x29, x30, [sp], #16
    ret

# pl_chan_send(Chan*, value).
.balign 4
.global pl_chan_send
pl_chan_send:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    stp x0, x1, [sp, #-16]!
    bl .Lmutex_lock_a
    ldp x0, x1, [sp], #16
    ldr x9, [x0, #16]
    and x10, x9, #63
    add x11, x0, #32
    str x1, [x11, x10, lsl #3]
    add x9, x9, #1
    str x9, [x0, #16]
    bl .Lmutex_unlock_a
    ldp x29, x30, [sp], #16
    ret

# pl_chan_recv(Chan*) -> value.
.balign 4
.global pl_chan_recv
pl_chan_recv:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    str x0, [sp, #-16]!
.shared_recv_loop_a:
    ldr x0, [sp]
    bl .Lmutex_lock_a
    ldr x0, [sp]
    ldr x9, [x0, #8]
    ldr x10, [x0, #16]
    cmp x9, x10
    b.ne .shared_recv_have_a
    bl .Lmutex_unlock_a
    mov x8, #124
    svc #0
    b .shared_recv_loop_a
.shared_recv_have_a:
    and x10, x9, #63
    add x11, x0, #32
    ldr x12, [x11, x10, lsl #3]
    add x9, x9, #1
    str x9, [x0, #8]
    str x12, [sp, #-16]!
    bl .Lmutex_unlock_a
    ldr x0, [sp], #16
    add sp, sp, #16
    ldp x29, x30, [sp], #16
    ret

.shared_err_a:
    mov x0, #1
    mov x8, #93
    svc #0

# pl_handle_clone(ptr, ref_offset): atomic increment.
.balign 4
.global pl_handle_clone
pl_handle_clone:
    add x9, x0, x1
.handle_clone_retry_a:
    ldaxr x10, [x9]
    add x10, x10, #1
    stlxr w11, x10, [x9]
    cbnz w11, .handle_clone_retry_a
    ret

# pl_handle_unref(ptr, ref_offset) -> 1 if the refcount reached 0.
.balign 4
.global pl_handle_unref
pl_handle_unref:
    add x9, x0, x1
.handle_unref_retry_a:
    ldaxr x10, [x9]
    sub x10, x10, #1
    stlxr w11, x10, [x9]
    cbnz w11, .handle_unref_retry_a
    cmp x10, #0
    cset w0, eq
    ret

# pl_shared_copy_str(Str*) -> Str* in the shared arena.
.balign 4
.global pl_shared_copy_str
pl_shared_copy_str:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    stp x0, x1, [sp, #-16]!
    ldr x1, [x0]
    str x1, [sp, #-16]!
    add x0, x1, #8
    add x0, x0, #15
    and x0, x0, #-16
    bl .Larena_alloc_a
    mov x10, x0
    ldr x1, [sp], #16
    str x1, [x10]
    add x9, x10, #8
    ldr x0, [sp], #16
    add x0, x0, #8
    mov x2, x1
.shared_scopy:
    cbz x2, .shared_scopy_done
    ldrb w3, [x0], #1
    strb w3, [x9], #1
    sub x2, x2, #1
    b .shared_scopy
.shared_scopy_done:
    mov x0, x10
    ldp x29, x30, [sp], #16
    ret

# pl_append_file(Str* path, Str* content): open/append and write all bytes.
.balign 4
.global pl_append_file
pl_append_file:
    sub sp, sp, #96
    str x1, [sp, #40]
    str x0, [sp, #56]
    ldr x10, [x0]
    mov x17, x10
    add x0, x10, #1
    add x0, x0, #15
    and x0, x0, #-16
    str x30, [sp, #64]
    bl .Lnew_alloc_a
    ldr x30, [sp, #64]
    mov x13, x0
    ldr x9, [sp, #56]
    add x9, x9, #8
    mov x14, x13
    mov x15, x17
.fs_append_path_copy:
    cbz x15, .fs_append_path_done
    ldrb w16, [x9], #1
    strb w16, [x14], #1
    sub x15, x15, #1
    b .fs_append_path_copy
.fs_append_path_done:
    strb wzr, [x13, x17]
    mov x0, #-100
    mov x1, x13
    mov x2, #1089
    mov x3, #0x1a4
    mov x8, #56
    svc #0
    cmp x0, #0
    b.lt .fs_append_err
    str x0, [sp, #0]
    mov x0, x13
    add x1, x17, #1
    bl .Lnew_free_a
    ldr x9, [sp, #40]
    ldr x10, [x9]
    str x10, [sp, #8]
    add x10, x9, #8
    str x10, [sp, #16]
.fs_append_loop:
    ldr x2, [sp, #8]
    cbz x2, .fs_append_done
    ldr x0, [sp, #0]
    ldr x1, [sp, #16]
    mov x8, #64
    svc #0
    cmp x0, #0
    b.le .fs_append_err
    ldr x1, [sp, #16]
    add x1, x1, x0
    str x1, [sp, #16]
    ldr x1, [sp, #8]
    sub x1, x1, x0
    str x1, [sp, #8]
    b .fs_append_loop
.fs_append_done:
    ldr x0, [sp, #0]
    mov x8, #57
    svc #0
    ldr x30, [sp, #64]
    add sp, sp, #96
    ret
.fs_append_err:
    adr x1, .fs_append_msg
    mov x2, #27
    mov x0, #2
    mov x8, #64
    svc #0
    mov x0, #1
    mov x8, #93
    svc #0

.balign 4
.fs_append_msg:
    .ascii "append: cannot write file"

# pl_list_push(list, value) -> list.
# Grows in place when the list is the top bump-allocation; otherwise copies
# to a fresh block and frees the old list.
.text
.balign 4
.global pl_list_push
pl_list_push:
    ldr x9, [x0]
    add x10, x9, #1
    add x11, x10, #1
    lsl x11, x11, #3
    add x11, x11, #15
    and x11, x11, #-16
    add x12, x9, #1
    lsl x12, x12, #3
    add x12, x12, #15
    and x12, x12, #-16
    add x13, x0, x12
    movz x14, #0x0100, lsl #16
    ldr x15, [x14]
    cmp x13, x15
    b.ne .push_alloc_f
    add x13, x0, x11
    ldr x16, [x14, #8]
    cmp x13, x16
    b.hi .push_alloc_f
    str x13, [x14]
    add x17, x0, #8
    str x1, [x17, x9, lsl #3]
    str x10, [x0]
    ret
.push_alloc_f:
    sub sp, sp, #64
    stp x29, x30, [sp, #48]
    str x0, [sp, #0]
    str x1, [sp, #8]
    str x9, [sp, #16]
    str x11, [sp, #24]
    ldr x0, [sp, #24]
    bl .Lnew_alloc_a
    str x0, [sp, #32]
    ldr x1, [sp, #0]
    ldr x2, [sp, #16]
    ldr x3, [sp, #8]
    ldr x4, [sp, #32]
    add x6, x1, #8
    add x7, x4, #8
    mov x8, #0
.push_copy_loop_f:
    cmp x8, x2
    b.hs .push_copy_done_f
    ldr x9, [x6, x8, lsl #3]
    str x9, [x7, x8, lsl #3]
    add x8, x8, #1
    b .push_copy_loop_f
.push_copy_done_f:
    str x3, [x7, x2, lsl #3]
    add x9, x2, #1
    str x9, [x4]
    add x10, x2, #1
    lsl x10, x10, #3
    add x10, x10, #15
    and x10, x10, #-16
    mov x0, x1
    mov x1, x10
    bl .Lfree_a
    ldr x0, [sp, #32]
    ldp x29, x30, [sp, #48]
    add sp, sp, #64
    ret
.push_oom_f:
    mov x0, #1
    mov x8, #93
    svc #0

# Fast fixed-size free-list allocator for the export heap.
.text
.balign 4
.Lnew_alloc_a:
    add x0, x0, #15
    and x0, x0, #-16
    cmp x0, #16
    b.hs .nalloc_size_ok
    mov x0, #16
.nalloc_size_ok:
    cmp x0, #65536
    b.hi .nalloc_large
    mov x9, x0
    lsr x9, x9, #4
    sub x9, x9, #1
    movz x10, #0x0100, lsl #16
    movk x10, #0xe198
    add x10, x10, x9, lsl #3
    ldr x11, [x10]
    cbz x11, .nalloc_bump
    ldr x12, [x11]
    str x12, [x10]
    mov x0, x11
    ret
.nalloc_large:
    sub x9, x0, #1
    clz x10, x9
    mov x11, #64
    sub x11, x11, x10
    sub x11, x11, #17
    cmp x11, #16
    b.hs .nalloc_oom
    movz x12, #0x0101, lsl #16
    movk x12, #0x6198
    add x12, x12, x11, lsl #3
    ldr x13, [x12]
    cbz x13, .nalloc_large_scan_init
    ldr x14, [x13]
    str x14, [x12]
    mov x0, x13
    ret
.nalloc_large_scan_init:
    mov x14, x11
    mov x15, x12
.nalloc_large_scan:
    cmp x14, #15
    b.hs .nalloc_large_bump
    add x14, x14, #1
    add x15, x15, #8
    ldr x13, [x15]
    cbz x13, .nalloc_large_scan
    ldr x16, [x13]
    str x16, [x15]
    b .nalloc_large_split
.nalloc_large_split:
    cmp x14, x11
    b.eq .nalloc_large_done
    sub x14, x14, #1
    mov x15, #1
    add x16, x14, #17
    lsl x15, x15, x16
    add x17, x13, x15
    movz x12, #0x0101, lsl #16
    movk x12, #0x6198
    add x12, x12, x14, lsl #3
    ldr x16, [x12]
    str x16, [x17]
    str x17, [x12]
    b .nalloc_large_split
.nalloc_large_done:
    mov x0, x13
    ret
.nalloc_large_bump:
    mov x14, #1
    add x15, x11, #17
    lsl x14, x14, x15
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x14
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .nalloc_oom
    str x11, [x9]
    mov x0, x10
    ret
.nalloc_bump:
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .nalloc_oom
    str x11, [x9]
    mov x0, x10
    ret
.nalloc_oom:
    mov x0, #2
    adr x1, .nalloc_msg
    mov x2, #8
    mov x8, #64
    svc #0
    mov x0, #42
    mov x8, #93
    svc #0
.nalloc_msg:
    .ascii "OOM 256\n"

.balign 4
.Lnew_free_a:
    movz x9, #0x0100, lsl #16
    movz x10, #0x80e0
    add x9, x9, x10
    ldr x10, [x9]
    cmp x0, x10
    b.lo .nfree_done
    movz x9, #0x0100, lsl #16
    ldr x11, [x9, #8]
    cmp x0, x11
    b.hs .nfree_done
    add x1, x1, #15
    and x1, x1, #-16
    cmp x1, #16
    b.hs .nfree_size_ok
    mov x1, #16
.nfree_size_ok:
    cmp x1, #65536
    b.hi .nfree_large
    lsr x9, x1, #4
    sub x9, x9, #1
    movz x10, #0x0100, lsl #16
    movk x10, #0xe198
    add x10, x10, x9, lsl #3
    ldr x11, [x10]
    str x11, [x0]
    str x0, [x10]
    ret
.nfree_large:
    sub x9, x1, #1
    clz x10, x9
    mov x11, #64
    sub x11, x11, x10
    sub x11, x11, #17
    cmp x11, #16
    b.hs .nfree_done
    movz x12, #0x0101, lsl #16
    movk x12, #0x6198
    add x12, x12, x11, lsl #3
    ldr x13, [x12]
    str x13, [x0]
    str x0, [x12]
.nfree_done:
    ret

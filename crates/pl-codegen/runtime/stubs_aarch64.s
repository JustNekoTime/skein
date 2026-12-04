# AArch64 syscall-заглушки M4c (минимальный набор: hello/arith).
# Сборка:
#   clang -target aarch64-linux-gnu -c stubs_aarch64.s -o stubs_aarch64.o
#   llvm-objcopy -O binary --only-section=.text stubs_aarch64.o stubs_aarch64.bin
.text

# _start: argc/argv со стека, вызов __pl_entry, exit(x0).
.global _start
_start:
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

# pl_println_int(i64): десятичное число + '\n'.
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

# pl_panic(Str*): сообщение в stderr + exit(101).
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
    bl pl_trace_dump
    mov x0, #101
    mov x8, #93
    svc #0

# pl_alloc(size) -> ptr: bump-allocator.
.global pl_alloc
pl_alloc:
    add x0, x0, #15
    and x0, x0, #-16
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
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
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .str_concat_oom
    str x11, [x9]
    mov x8, x10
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
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .list_concat_oom
    str x11, [x9]
    mov x8, x10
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

# pl_args_list(argc, argv) -> [Str]; argv[0] пропускается.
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
# Native backtrace: shadow stack активных PL-функций.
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


# pl_list_slice(list, start) -> новый list* с элементами [start..].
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


# pl_list_get_safe(list, index) -> i64; 0 при выходе за границы.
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


# pl_println_char(codepoint): UTF-8 символ + '\n'.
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
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .int_str_oom
    str x11, [x9]
    mov x8, x10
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
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .bool_oom
    str x11, [x9]
    mov x8, x10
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
    movz x9, #0x0100, lsl #16
    ldr x10, [x9]
    add x11, x10, x0
    ldr x12, [x9, #8]
    cmp x11, x12
    b.hi .charstr_oom
    str x11, [x9]
    mov x8, x10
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


# pl_println_float(f64): 6 знаков после точки + '\n'.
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
    cbz x5, .floatstr_alloc
    ldrb w14, [x11], #1
    strb w14, [x4], #1
    sub x5, x5, #1
    b .floatstr_frac_copy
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

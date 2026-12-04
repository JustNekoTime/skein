# Syscall/runtime-заглушки M4b. Байты встроены в ../src/lib.rs.
# Собирать для сверки:
#   as --64 stubs.s -o stubs.o && objdump -d -Mintel stubs.o
.intel_syntax noprefix
.text

# Адреса runtime-глобалов и heap. ELF-линкер резервирует этот сегмент.
.set HEAP_CUR, 0x01000000
.set HEAP_END, 0x01000008
.set TRACE_DEPTH, 0x01000010
.set TRACE_STACK, 0x01000018
.set TRACE_MAX, 4096

# _start: передаёт argc/argv в __pl_entry; rel32 патчится линкером.
.global _start
_start:
    mov rdi, [rsp]       # argc
    lea rsi, [rsp+8]     # argv
    call __pl_entry
    mov edi, eax
    mov eax, 60          # exit
    syscall

# pl_print(ptr, len): write(1, ptr, len)
.global pl_print
pl_print:
    mov edx, esi
    mov rsi, rdi
    mov edi, 1
    mov eax, 1           # write
    syscall
    ret

# pl_println_int(i64): десятичное число + '\n'.
.global pl_println_int
pl_println_int:
    sub rsp, 48
    mov rax, rdi
    xor r8d, r8d
    test rax, rax
    jns .positive
    mov r8d, 1
    neg rax
.positive:
    lea r9, [rsp+40]
    mov rsi, r9
    mov r10, 10
.convert:
    xor edx, edx
    div r10
    add dl, '0'
    dec rsi
    mov [rsi], dl
    test rax, rax
    jnz .convert
    test r8d, r8d
    jz .write
    dec rsi
    mov byte ptr [rsi], '-'
.write:
    mov rdx, r9
    sub rdx, rsi
    mov edi, 1
    mov eax, 1           # write
    syscall
    mov byte ptr [rsp+40], 10
    lea rsi, [rsp+40]
    mov edx, 1
    mov edi, 1
    mov eax, 1           # write
    syscall
    add rsp, 48
    ret

# pl_alloc(size) -> ptr: bump-allocator в фиксированном heap-сегменте.
.global pl_alloc
pl_alloc:
    add rdi, 15
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, rdi
    cmp rcx, qword ptr [HEAP_END]
    ja .alloc_oom
    mov qword ptr [HEAP_CUR], rcx
    ret
.alloc_oom:
    mov edi, 1
    mov eax, 60          # exit
    syscall

# pl_println_str(Str*): len в [ptr], байты с ptr+8, затем '\n'.
.global pl_println_str
pl_println_str:
    mov rdx, [rdi]
    lea rsi, [rdi+8]
    mov edi, 1
    mov eax, 1           # write
    syscall
    mov byte ptr [rsp-1], 10
    lea rsi, [rsp-1]
    mov edx, 1
    mov edi, 1
    mov eax, 1           # write
    syscall
    ret

# pl_str_concat(a, b) -> новый Str*.
.global pl_str_concat
pl_str_concat:
    sub rsp, 32
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov rax, [rdi]
    mov rcx, [rsi]
    mov [rsp+16], rax
    mov [rsp+24], rcx
    lea rdi, [rax+rcx+8]
    add rdi, 15
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, rdi
    cmp rcx, qword ptr [HEAP_END]
    ja .concat_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r8, rax
    mov rdx, [rsp+16]
    add rdx, [rsp+24]
    mov [r8], rdx
    mov rsi, [rsp]
    add rsi, 8
    lea rdi, [r8+8]
    mov rcx, [rsp+16]
    rep movsb
    mov rsi, [rsp+8]
    add rsi, 8
    mov rcx, [rsp+24]
    rep movsb
    mov rax, r8
    add rsp, 32
    ret
.concat_oom:
    mov edi, 1
    mov eax, 60          # exit
    syscall

# pl_str_eq(a, b) -> Bool.
.global pl_str_eq
pl_str_eq:
    mov rax, [rdi]
    cmp rax, [rsi]
    jne .eq_false
    add rdi, 8
    add rsi, 8
    test rax, rax
    jz .eq_true
.eq_loop:
    mov cl, [rdi]
    cmp cl, [rsi]
    jne .eq_false
    inc rdi
    inc rsi
    dec rax
    jnz .eq_loop
.eq_true:
    mov eax, 1
    ret
.eq_false:
    xor eax, eax
    ret

# pl_str_len(Str*) -> i64.
.global pl_str_len
pl_str_len:
    mov rax, [rdi]
    ret

# pl_list_get(list, index) -> i64; выход за границы завершает процесс.
.global pl_list_get
pl_list_get:
    mov rax, [rdi]
    cmp rsi, rax
    jae .list_get_bad
    mov rax, [rdi+rsi*8+8]
    ret
.list_get_bad:
    mov edi, 1
    mov eax, 60          # exit
    syscall

# pl_list_concat(a, b) -> новый list*.
.global pl_list_concat
pl_list_concat:
    sub rsp, 32
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov rax, [rdi]
    mov rcx, [rsi]
    mov [rsp+16], rax
    mov [rsp+24], rcx
    lea rdx, [rax+rcx]
    lea rdi, [rdx*8+8]
    add rdi, 15
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, rdi
    cmp rcx, qword ptr [HEAP_END]
    ja .list_concat_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r8, rax
    mov rdx, [rsp+16]
    add rdx, [rsp+24]
    mov [r8], rdx
    mov rsi, [rsp]
    add rsi, 8
    lea rdi, [r8+8]
    mov rcx, [rsp+16]
    rep movsq
    mov rsi, [rsp+8]
    add rsi, 8
    mov rcx, [rsp+24]
    rep movsq
    mov rax, r8
    add rsp, 32
    ret
.list_concat_oom:
    mov edi, 1
    mov eax, 60          # exit
    syscall

# pl_args_list(argc, argv) -> [Str]; argv[0] пропускается.
.global pl_args_list
pl_args_list:
    sub rsp, 64
    mov [rsp], rdi
    mov [rsp+8], rsi
    xor ecx, ecx
    cmp rdi, 1
    jbe .args_count
    lea rcx, [rdi-1]
.args_count:
    mov [rsp+16], rcx
    lea rdi, [rcx*8+8]
    add rdi, 15
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rdi
    cmp rdx, qword ptr [HEAP_END]
    ja .args_oom
    mov qword ptr [HEAP_CUR], rdx
    mov [rsp+24], rax
    mov rdx, [rsp+16]
    mov [rax], rdx
    mov qword ptr [rsp+32], 1
.args_loop:
    mov rax, [rsp+32]
    cmp rax, [rsp]
    jae .args_done
    mov rcx, [rsp+8]
    mov rdi, [rcx+rax*8]
    xor rdx, rdx
.args_strlen:
    cmp byte ptr [rdi+rdx], 0
    je .args_have_len
    inc rdx
    jmp .args_strlen
.args_have_len:
    mov [rsp+40], rdi
    mov [rsp+48], rdx
    lea rdi, [rdx+8]
    add rdi, 15
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, rdi
    cmp rcx, qword ptr [HEAP_END]
    ja .args_oom
    mov qword ptr [HEAP_CUR], rcx
    mov rdx, [rsp+48]
    mov [rax], rdx
    mov r8, rax
    mov rsi, [rsp+40]
    lea rdi, [r8+8]
    mov rcx, [rsp+48]
    rep movsb
    mov rax, [rsp+24]
    mov rcx, [rsp+32]
    dec rcx
    mov [rax+rcx*8+8], r8
    inc qword ptr [rsp+32]
    jmp .args_loop
.args_done:
    mov rax, [rsp+24]
    add rsp, 64
    ret
.args_oom:
    mov edi, 1
    mov eax, 60          # exit
    syscall

# pl_panic(Str*): пишет сообщение в stderr и завершает процесс с кодом 101.
.global pl_panic
pl_panic:
    mov rdx, [rdi]
    lea rsi, [rdi+8]
    mov edi, 2
    mov eax, 1           # write
    syscall
    mov byte ptr [rsp-1], 10
    lea rsi, [rsp-1]
    mov edx, 1
    mov edi, 2
    mov eax, 1           # write
    syscall
    call pl_trace_dump
    mov edi, 101
    mov eax, 60          # exit
    syscall

# pl_exit(code): немедленное завершение процесса.
.global pl_exit
pl_exit:
    mov eax, 60
    syscall


# ---------------------------------------------------------------------
# Native backtrace: shadow stack активных PL-функций.
# pl_trace_enter(Str* name), pl_trace_leave(), pl_trace_dump().
# ---------------------------------------------------------------------
.global pl_trace_enter
pl_trace_enter:
    mov rax, qword ptr [TRACE_DEPTH]
    cmp rax, TRACE_MAX
    jae .trace_enter_done
    lea rcx, [TRACE_STACK]
    mov qword ptr [rcx + rax*8], rdi
    inc rax
    mov qword ptr [TRACE_DEPTH], rax
.trace_enter_done:
    ret

.global pl_trace_leave
pl_trace_leave:
    mov rax, qword ptr [TRACE_DEPTH]
    test rax, rax
    jz .trace_leave_done
    dec rax
    mov qword ptr [TRACE_DEPTH], rax
.trace_leave_done:
    ret

.local pl_trace_dump
pl_trace_dump:
    mov r12, qword ptr [TRACE_DEPTH]
.trace_dump_loop:
    test r12, r12
    jz .trace_dump_done
    dec r12
    lea rcx, [TRACE_STACK]
    mov r13, qword ptr [rcx + r12*8]
    mov rdx, qword ptr [r13]
    lea rsi, [r13+8]
    mov edi, 2
    mov eax, 1           # write
    syscall
    mov byte ptr [rsp-1], 10
    lea rsi, [rsp-1]
    mov edx, 1
    mov edi, 2
    mov eax, 1           # write
    syscall
    jmp .trace_dump_loop
.trace_dump_done:
    ret


# pl_list_slice(list, start) -> новый list* с элементами [start..].
.global pl_list_slice
pl_list_slice:
    sub rsp, 32
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov rax, [rdi]
    cmp rsi, rax
    ja .slice_bad
    sub rax, rsi
    mov [rsp+16], rax
    lea rdi, [rax*8+8]
    add rdi, 15
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, rdi
    cmp rcx, qword ptr [HEAP_END]
    ja .slice_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r8, rax
    mov rdx, [rsp+16]
    mov [r8], rdx
    mov rsi, [rsp]
    mov rcx, [rsp+8]
    lea rsi, [rsi+rcx*8+8]
    lea rdi, [r8+8]
    mov rcx, rdx
    rep movsq
    mov rax, r8
    add rsp, 32
    ret
.slice_bad:
.slice_oom:
    mov edi, 1
    mov eax, 60          # exit
    syscall


# pl_list_get_safe(list, index) -> i64; 0 при выходе за границы.
.global pl_list_get_safe
pl_list_get_safe:
    mov rax, [rdi]
    cmp rsi, rax
    jae .list_safe_zero
    mov rax, [rdi+rsi*8+8]
    ret
.list_safe_zero:
    xor eax, eax
    ret


# pl_println_char(codepoint): UTF-8 символ + '\n'.
.global pl_println_char
pl_println_char:
    sub rsp, 16
    mov rax, rdi
    lea rsi, [rsp]
    cmp rax, 0x80
    jb .char_ascii
    cmp rax, 0x800
    jb .char_two
    cmp rax, 0x10000
    jb .char_three
    mov rcx, rax
    shr rcx, 18
    or cl, 0xF0
    mov [rsi], cl
    mov rcx, rax
    shr rcx, 12
    and cl, 0x3F
    or cl, 0x80
    mov [rsi+1], cl
    mov rcx, rax
    shr rcx, 6
    and cl, 0x3F
    or cl, 0x80
    mov [rsi+2], cl
    and al, 0x3F
    or al, 0x80
    mov [rsi+3], al
    mov edx, 4
    jmp .char_write
.char_three:
    mov rcx, rax
    shr rcx, 12
    or cl, 0xE0
    mov [rsi], cl
    mov rcx, rax
    shr rcx, 6
    and cl, 0x3F
    or cl, 0x80
    mov [rsi+1], cl
    and al, 0x3F
    or al, 0x80
    mov [rsi+2], al
    mov edx, 3
    jmp .char_write
.char_two:
    mov rcx, rax
    shr rcx, 6
    or cl, 0xC0
    mov [rsi], cl
    and al, 0x3F
    or al, 0x80
    mov [rsi+1], al
    mov edx, 2
    jmp .char_write
.char_ascii:
    mov [rsi], al
    mov edx, 1
.char_write:
    mov edi, 1
    mov eax, 1
    syscall
    mov byte ptr [rsp+4], 10
    lea rsi, [rsp+4]
    mov edx, 1
    mov edi, 1
    mov eax, 1
    syscall
    add rsp, 16
    ret


# pl_int_to_str(i64) -> Str*.
.global pl_int_to_str
pl_int_to_str:
    sub rsp, 64
    mov rax, rdi
    xor r8d, r8d
    test rax, rax
    jns .int_str_pos
    mov r8d, 1
    neg rax
.int_str_pos:
    lea r9, [rsp+40]
    mov rsi, r9
    mov r10, 10
.int_str_convert:
    xor edx, edx
    div r10
    add dl, '0'
    dec rsi
    mov [rsi], dl
    test rax, rax
    jnz .int_str_convert
    test r8d, r8d
    jz .int_str_len
    dec rsi
    mov byte ptr [rsi], '-'
.int_str_len:
    mov rcx, r9
    sub rcx, rsi
    mov [rsp+48], rcx
    lea rdi, [rcx+8]
    add rdi, 15
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rdi
    cmp rdx, qword ptr [HEAP_END]
    ja .int_str_oom
    mov qword ptr [HEAP_CUR], rdx
    mov r8, rax
    mov rcx, [rsp+48]
    mov [r8], rcx
    lea rdi, [r8+8]
    rep movsb
    mov rax, r8
    add rsp, 64
    ret
.int_str_oom:
    mov edi, 1
    mov eax, 60          # exit
    syscall


# pl_bool_to_str(bool) -> Str*.
.global pl_bool_to_str
pl_bool_to_str:
    sub rsp, 16
    lea rsi, [rip + .bool_false_data]
    mov ecx, 5
    test rdi, rdi
    jz .bool_alloc
    lea rsi, [rip + .bool_true_data]
    mov ecx, 4
.bool_alloc:
    mov [rsp], rcx
    lea rdi, [rcx+8]
    add rdi, 15
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rdi
    cmp rdx, qword ptr [HEAP_END]
    ja .bool_oom
    mov qword ptr [HEAP_CUR], rdx
    mov r8, rax
    mov rcx, [rsp]
    mov [r8], rcx
    lea rdi, [r8+8]
    rep movsb
    mov rax, r8
    add rsp, 16
    ret
.bool_oom:
    mov edi, 1
    mov eax, 60
    syscall

# pl_char_to_str(codepoint) -> Str*.
.global pl_char_to_str
pl_char_to_str:
    sub rsp, 48
    mov rax, rdi
    lea rsi, [rsp]
    cmp rax, 0x80
    jb .charstr_ascii
    cmp rax, 0x800
    jb .charstr_two
    cmp rax, 0x10000
    jb .charstr_three
    mov rcx, rax
    shr rcx, 18
    or cl, 0xF0
    mov [rsi], cl
    mov rcx, rax
    shr rcx, 12
    and cl, 0x3F
    or cl, 0x80
    mov [rsi+1], cl
    mov rcx, rax
    shr rcx, 6
    and cl, 0x3F
    or cl, 0x80
    mov [rsi+2], cl
    and al, 0x3F
    or al, 0x80
    mov [rsi+3], al
    mov ecx, 4
    jmp .charstr_alloc
.charstr_three:
    mov rcx, rax
    shr rcx, 12
    or cl, 0xE0
    mov [rsi], cl
    mov rcx, rax
    shr rcx, 6
    and cl, 0x3F
    or cl, 0x80
    mov [rsi+1], cl
    and al, 0x3F
    or al, 0x80
    mov [rsi+2], al
    mov ecx, 3
    jmp .charstr_alloc
.charstr_two:
    mov rcx, rax
    shr rcx, 6
    or cl, 0xC0
    mov [rsi], cl
    and al, 0x3F
    or al, 0x80
    mov [rsi+1], al
    mov ecx, 2
    jmp .charstr_alloc
.charstr_ascii:
    mov [rsi], al
    mov ecx, 1
.charstr_alloc:
    mov [rsp+32], rcx
    lea rdi, [rcx+8+15]
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rdi
    cmp rdx, qword ptr [HEAP_END]
    ja .charstr_oom
    mov qword ptr [HEAP_CUR], rdx
    mov r8, rax
    mov rcx, [rsp+32]
    mov [r8], rcx
    lea rdi, [r8+8]
    lea rsi, [rsp]
    rep movsb
    mov rax, r8
    add rsp, 48
    ret
.charstr_oom:
    mov edi, 1
    mov eax, 60
    syscall

.local .bool_true_data
.bool_true_data:
    .ascii "true"
.local .bool_false_data
.bool_false_data:
    .ascii "false"


# pl_println_float(f64): 6 знаков после точки + '\n'.
.global pl_println_float
pl_println_float:
    sub rsp, 8
    call .float_to_str_local
    mov rsi, rax
    mov rdx, [rsi]
    add rsi, 8
    mov edi, 1
    mov eax, 1
    syscall
    mov byte ptr [rsp], 10
    lea rsi, [rsp]
    mov edx, 1
    mov edi, 1
    mov eax, 1
    syscall
    add rsp, 8
    ret

.global pl_float_to_str
pl_float_to_str:
.local .float_to_str_local
.float_to_str_local:
    sub rsp, 192
    movsd xmm1, qword ptr [rip + .float_1e6]
    mulsd xmm0, xmm1
    cvtsd2si rax, xmm0
    xor r8d, r8d
    test rax, rax
    jns .floatstr_pos
    mov r8d, 1
    neg rax
.floatstr_pos:
    lea r9, [rsp+128]
    mov rsi, r9
    mov r10, 10
.floatstr_convert:
    xor edx, edx
    div r10
    add dl, '0'
    dec rsi
    mov [rsi], dl
    test rax, rax
    jnz .floatstr_convert
.floatstr_pad:
    mov rcx, r9
    sub rcx, rsi
    cmp rcx, 7
    jae .floatstr_format
    dec rsi
    mov byte ptr [rsi], '0'
    jmp .floatstr_pad
.floatstr_format:
    mov r11, r9
    sub r11, rsi
    mov rcx, r11
    sub rcx, 6
    lea rdi, [rsp]
    test r8d, r8d
    jz .floatstr_no_sign
    mov byte ptr [rdi], '-'
    inc rdi
.floatstr_no_sign:
    rep movsb
    mov byte ptr [rdi], '.'
    inc rdi
    mov rcx, 6
    rep movsb
    mov rdx, rdi
    lea rsi, [rsp]
    sub rdx, rsi
    mov [rsp+160], rdx
    mov rcx, rdx
    lea rdi, [rcx+8+15]
    and rdi, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, rdi
    cmp rcx, qword ptr [HEAP_END]
    ja .floatstr_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r8, rax
    mov rcx, [rsp+160]
    mov [r8], rcx
    lea rdi, [r8+8]
    lea rsi, [rsp]
    rep movsb
    mov rax, r8
    add rsp, 192
    ret
.floatstr_oom:
    mov edi, 1
    mov eax, 60
    syscall

.local .float_1e6
.float_1e6:
    .quad 0x412e848000000000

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
.set ENVP, 0x01008018
.set AUXV, 0x01008020
.set TLS_BASE, 0x01008040
.set SIGACTION, 0x01008080
.set ALTSTACK, 0x010080a0
.set ALTSTACK_MEM, 0x01008100
.set ALTSTACK_SIZE, 16384

# _start: передаёт argc/argv в __pl_entry; rel32 патчится линкером.
.global _start
_start:
    mov rdi, [rsp]       # argc
    lea rsi, [rsp+8]     # argv
    lea rax, [rsi+rdi*8+8]
    mov qword ptr [ENVP], rax
    mov rcx, rax
.env_scan:
    mov rdx, [rcx]
    test rdx, rdx
    jz .env_scan_done
    add rcx, 8
    jmp .env_scan
.env_scan_done:
    add rcx, 8
    mov qword ptr [AUXV], rcx
    mov eax, 158         # arch_prctl
    mov edi, 0x1002      # ARCH_SET_FS
    lea rsi, [TLS_BASE]
    syscall
    mov qword ptr [ALTSTACK], ALTSTACK_MEM
    mov qword ptr [ALTSTACK+8], 0
    mov qword ptr [ALTSTACK+16], ALTSTACK_SIZE
    mov eax, 131         # sigaltstack
    lea rdi, [ALTSTACK]
    xor esi, esi
    syscall
    lea rax, [rip + pl_signal_handler]
    mov qword ptr [SIGACTION], rax
    lea rax, [rip + pl_signal_restorer]
    mov qword ptr [SIGACTION+8], 0x0c000000
    mov qword ptr [SIGACTION+16], rax
    mov qword ptr [SIGACTION+24], 0
    mov edi, 4           # SIGILL
    lea rsi, [SIGACTION]
    xor edx, edx
    mov r10d, 8
    mov eax, 13
    syscall
    mov edi, 7           # SIGBUS
    lea rsi, [SIGACTION]
    xor edx, edx
    mov r10d, 8
    mov eax, 13
    syscall
    mov edi, 8           # SIGFPE
    lea rsi, [SIGACTION]
    xor edx, edx
    mov r10d, 8
    mov eax, 13
    syscall
    mov edi, 11          # SIGSEGV
    lea rsi, [SIGACTION]
    xor edx, edx
    mov r10d, 8
    mov eax, 13
    syscall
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


# pl_int_fmt(i64 value, i64 base, i64 width, i64 uppercase) -> Str*.
.global pl_int_fmt
pl_int_fmt:
    sub rsp, 96
    mov rax, rdi
    mov r10, rsi
    mov r11, rdx
    mov r8, rcx
    mov qword ptr [rsp+80], 0
    cmp r10, 10
    jne .ifmt_setup
    test rax, rax
    jns .ifmt_setup
    mov qword ptr [rsp+80], 1
    neg rax
.ifmt_setup:
    lea r9, [rsp+64]
    mov rsi, r9
    test rax, rax
    jnz .ifmt_loop
    dec rsi
    mov byte ptr [rsi], '0'
    jmp .ifmt_pad
.ifmt_loop:
    xor edx, edx
    div r10
    cmp rdx, 10
    jb .ifmt_digit
    add dl, 'a' - 10
    test r8, r8
    jz .ifmt_store
    sub dl, 32
    jmp .ifmt_store
.ifmt_digit:
    add dl, '0'
.ifmt_store:
    dec rsi
    mov [rsi], dl
    test rax, rax
    jnz .ifmt_loop
.ifmt_pad:
    mov rcx, r9
    sub rcx, rsi
    cmp qword ptr [rsp+80], 0
    je .ifmt_pad_check
    inc rcx
.ifmt_pad_check:
    cmp rcx, r11
    jae .ifmt_sign
    dec rsi
    mov byte ptr [rsi], '0'
    inc rcx
    jmp .ifmt_pad_check
.ifmt_sign:
    cmp qword ptr [rsp+80], 0
    je .ifmt_len
    dec rsi
    mov byte ptr [rsi], '-'
.ifmt_len:
    mov rcx, r9
    sub rcx, rsi
    mov [rsp+72], rcx
    add rcx, 8
    add rcx, 15
    and rcx, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rcx
    cmp rdx, qword ptr [HEAP_END]
    ja .ifmt_oom
    mov qword ptr [HEAP_CUR], rdx
    mov r8, rax
    mov rcx, [rsp+72]
    mov [r8], rcx
    lea rdi, [r8+8]
    rep movsb
    mov rax, r8
    add rsp, 96
    ret
.ifmt_oom:
    mov edi, 1
    mov eax, 60
    syscall


# pl_bytes_get(Bytes*, i64) -> i64.
.p2align 4
.global pl_bytes_get
pl_bytes_get:
    mov rax, [rdi]
    test rsi, rsi
    js .bytes_get_err
    cmp rsi, rax
    jae .bytes_get_err
    movzx eax, byte ptr [rdi+rsi+8]
    ret
.bytes_get_err:
    lea rsi, [rip + .bytes_get_msg]
    mov edx, offset .bytes_get_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.bytes_get_msg:
    .ascii "bytes_get: index out of range"
.set .bytes_get_msg_len, . - .bytes_get_msg

# pl_bytes_slice(Bytes*, i64 start, i64 end) -> Bytes*.
.global pl_bytes_slice
pl_bytes_slice:
    mov r8, [rdi]
    test rsi, rsi
    js .bytes_slice_err
    test rdx, rdx
    js .bytes_slice_err
    cmp rsi, rdx
    ja .bytes_slice_err
    cmp rdx, r8
    ja .bytes_slice_err
    mov r9, rdx
    sub r9, rsi
    mov r10, r9
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .bytes_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rax], r9
    lea rdi, [rdi+rsi+8]
    lea rdx, [rax+8]
    mov rcx, r9
    mov rsi, rdi
    mov rdi, rdx
    rep movsb
    ret
.bytes_slice_err:
    lea rsi, [rip + .bytes_slice_msg]
    mov edx, offset .bytes_slice_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.bytes_slice_msg:
    .ascii "bytes_slice: range is invalid"
.set .bytes_slice_msg_len, . - .bytes_slice_msg

# pl_bytes_patch(Bytes*, i64 offset, Bytes*) -> Bytes*.
.global pl_bytes_patch
pl_bytes_patch:
    mov r8, [rdi]
    mov r9, [rdx]
    test rsi, rsi
    js .bytes_patch_err
    cmp rsi, r8
    ja .bytes_patch_err
    mov r10, r8
    sub r10, rsi
    cmp r9, r10
    ja .bytes_patch_err
    mov r10, r8
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .bytes_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r11, rax
    mov [r11], r8
    mov r8, rsi
    lea rsi, [rdi+8]
    lea rdi, [r11+8]
    mov rcx, [r11]
    rep movsb
    lea rdi, [r11+8+r8]
    lea rsi, [rdx+8]
    mov rcx, r9
    rep movsb
    mov rax, r11
    ret
.bytes_patch_err:
    lea rsi, [rip + .bytes_patch_msg]
    mov edx, offset .bytes_patch_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.bytes_patch_msg:
    .ascii "bytes_patch: range is invalid"
.set .bytes_patch_msg_len, . - .bytes_patch_msg

# pl_bytes_to_str(Bytes*) -> Str*; проверяет UTF-8.
.global pl_bytes_to_str
pl_bytes_to_str:
    mov rcx, [rdi]
    lea rsi, [rdi+8]
.bytes_utf8_loop:
    test rcx, rcx
    jz .bytes_utf8_ok
    movzx eax, byte ptr [rsi]
    cmp eax, 0x80
    jb .bytes_utf8_one
    cmp eax, 0xC2
    jb .bytes_utf8_bad
    cmp eax, 0xE0
    jb .bytes_utf8_two
    cmp eax, 0xF0
    jb .bytes_utf8_three
    cmp eax, 0xF5
    jb .bytes_utf8_four
    jmp .bytes_utf8_bad
.bytes_utf8_one:
    inc rsi
    dec rcx
    jmp .bytes_utf8_loop
.bytes_utf8_two:
    cmp rcx, 2
    jb .bytes_utf8_bad
    movzx edx, byte ptr [rsi+1]
    and edx, 0xC0
    cmp edx, 0x80
    jne .bytes_utf8_bad
    add rsi, 2
    sub rcx, 2
    jmp .bytes_utf8_loop
.bytes_utf8_three:
    cmp rcx, 3
    jb .bytes_utf8_bad
    movzx edx, byte ptr [rsi+1]
    movzx r8d, byte ptr [rsi]
    cmp r8d, 0xE0
    jne .bytes_utf8_three_not_e0
    cmp edx, 0xA0
    jb .bytes_utf8_bad
    cmp edx, 0xBF
    ja .bytes_utf8_bad
    jmp .bytes_utf8_three_last
.bytes_utf8_three_not_e0:
    cmp r8d, 0xED
    jne .bytes_utf8_three_any
    cmp edx, 0x80
    jb .bytes_utf8_bad
    cmp edx, 0x9F
    ja .bytes_utf8_bad
    jmp .bytes_utf8_three_last
.bytes_utf8_three_any:
    and edx, 0xC0
    cmp edx, 0x80
    jne .bytes_utf8_bad
.bytes_utf8_three_last:
    movzx edx, byte ptr [rsi+2]
    and edx, 0xC0
    cmp edx, 0x80
    jne .bytes_utf8_bad
    add rsi, 3
    sub rcx, 3
    jmp .bytes_utf8_loop
.bytes_utf8_four:
    cmp rcx, 4
    jb .bytes_utf8_bad
    movzx edx, byte ptr [rsi+1]
    movzx r8d, byte ptr [rsi]
    cmp r8d, 0xF0
    jne .bytes_utf8_four_not_f0
    cmp edx, 0x90
    jb .bytes_utf8_bad
    cmp edx, 0xBF
    ja .bytes_utf8_bad
    jmp .bytes_utf8_four_last
.bytes_utf8_four_not_f0:
    cmp r8d, 0xF4
    jne .bytes_utf8_four_any
    cmp edx, 0x80
    jb .bytes_utf8_bad
    cmp edx, 0x8F
    ja .bytes_utf8_bad
    jmp .bytes_utf8_four_last
.bytes_utf8_four_any:
    and edx, 0xC0
    cmp edx, 0x80
    jne .bytes_utf8_bad
.bytes_utf8_four_last:
    movzx edx, byte ptr [rsi+2]
    and edx, 0xC0
    cmp edx, 0x80
    jne .bytes_utf8_bad
    movzx edx, byte ptr [rsi+3]
    and edx, 0xC0
    cmp edx, 0x80
    jne .bytes_utf8_bad
    add rsi, 4
    sub rcx, 4
    jmp .bytes_utf8_loop
.bytes_utf8_ok:
    mov rax, rdi
    ret
.bytes_utf8_bad:
    lea rsi, [rip + .bytes_utf8_msg]
    mov edx, offset .bytes_utf8_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.bytes_utf8_msg:
    .ascii "bytes_to_str: invalid UTF-8"
.set .bytes_utf8_msg_len, . - .bytes_utf8_msg

# pl_bytes_display(Bytes*) -> Str*; формат b"..." с \xNN.
.global pl_bytes_display
pl_bytes_display:
    mov r8, [rdi]
    mov r9, rdi
    mov r10, r8
    shl r10, 2
    add r10, 3
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .bytes_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r11, rax
    lea r10, [r11+8]
    mov byte ptr [r10], 'b'
    mov byte ptr [r10+1], '"'
    add r10, 2
    xor ecx, ecx
.bytes_display_loop:
    cmp rcx, r8
    jae .bytes_display_end
    movzx eax, byte ptr [r9+rcx+8]
    cmp eax, 0x20
    jb .bytes_display_escape
    cmp eax, 0x7e
    ja .bytes_display_escape
    cmp eax, '"'
    je .bytes_display_quote
    cmp eax, 92
    je .bytes_display_slash
    mov [r10], al
    inc r10
    jmp .bytes_display_next
.bytes_display_slash:
    mov byte ptr [r10], 92
    mov byte ptr [r10+1], 92
    add r10, 2
    jmp .bytes_display_next
.bytes_display_quote:
    mov byte ptr [r10], 92
    mov byte ptr [r10+1], 34
    add r10, 2
    jmp .bytes_display_next
.bytes_display_escape:
    mov byte ptr [r10], 92
    mov byte ptr [r10+1], 'x'
    mov edx, eax
    shr edx, 4
    cmp edx, 10
    jb .bytes_display_high_digit
    add edx, 'a' - 10
    jmp .bytes_display_high_store
.bytes_display_high_digit:
    add edx, '0'
.bytes_display_high_store:
    mov [r10+2], dl
    and eax, 0xF
    cmp eax, 10
    jb .bytes_display_low_digit
    add eax, 'a' - 10
    jmp .bytes_display_low_store
.bytes_display_low_digit:
    add eax, '0'
.bytes_display_low_store:
    mov [r10+3], al
    add r10, 4
.bytes_display_next:
    inc rcx
    jmp .bytes_display_loop
.bytes_display_end:
    mov byte ptr [r10], '"'
    inc r10
    lea rax, [r11+8]
    mov rdx, r10
    sub rdx, rax
    mov [r11], rdx
    mov rax, r11
    ret

# pl_println_bytes(Bytes*).
.global pl_println_bytes
pl_println_bytes:
    mov r8, [rdi]
    mov r9, rdi
    mov r10, r8
    shl r10, 2
    add r10, 3
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .bytes_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r11, rax
    lea r10, [r11+8]
    mov byte ptr [r10], 'b'
    mov byte ptr [r10+1], '"'
    add r10, 2
    xor ecx, ecx
.bytes_print_loop:
    cmp rcx, r8
    jae .bytes_print_end
    movzx eax, byte ptr [r9+rcx+8]
    cmp eax, 0x20
    jb .bytes_print_escape
    cmp eax, 0x7e
    ja .bytes_print_escape
    cmp eax, '"'
    je .bytes_print_quote
    cmp eax, 92
    je .bytes_print_slash
    mov [r10], al
    inc r10
    jmp .bytes_print_next
.bytes_print_slash:
    mov byte ptr [r10], 92
    mov byte ptr [r10+1], 92
    add r10, 2
    jmp .bytes_print_next
.bytes_print_quote:
    mov byte ptr [r10], 92
    mov byte ptr [r10+1], 34
    add r10, 2
    jmp .bytes_print_next
.bytes_print_escape:
    mov byte ptr [r10], 92
    mov byte ptr [r10+1], 'x'
    mov edx, eax
    shr edx, 4
    cmp edx, 10
    jb .bytes_print_high_digit
    add edx, 'a' - 10
    jmp .bytes_print_high_store
.bytes_print_high_digit:
    add edx, '0'
.bytes_print_high_store:
    mov [r10+2], dl
    and eax, 0xF
    cmp eax, 10
    jb .bytes_print_low_digit
    add eax, 'a' - 10
    jmp .bytes_print_low_store
.bytes_print_low_digit:
    add eax, '0'
.bytes_print_low_store:
    mov [r10+3], al
    add r10, 4
.bytes_print_next:
    inc rcx
    jmp .bytes_print_loop
.bytes_print_end:
    mov byte ptr [r10], '"'
    inc r10
    lea rsi, [r11+8]
    mov rdx, r10
    sub rdx, rsi
    mov edi, 1
    mov eax, 1
    syscall
    mov byte ptr [rsp-8], 10
    lea rsi, [rsp-8]
    mov edx, 1
    mov edi, 1
    mov eax, 1
    syscall
    ret
.bytes_oom:
    mov edi, 1
    mov eax, 60
    syscall


# pl_read_file(Str* path) -> Str* (или Bytes*, layout одинаков).
.p2align 4
.global pl_read_file
pl_read_file:
    sub rsp, 64
    mov r8, [rdi]
    mov r9, r8
    add r9, 1
    add r9, 15
    and r9, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r9
    cmp rcx, qword ptr [HEAP_END]
    ja .fs_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r10, rax
    mov rcx, r8
    lea rsi, [rdi+8]
    mov rdi, r10
    rep movsb
    mov byte ptr [r10+r8], 0
    mov rdi, r10
    xor esi, esi
    xor edx, edx
    mov eax, 2
    syscall
    test rax, rax
    js .read_file_err
    mov [rsp], rax
    mov rdi, rax
    xor esi, esi
    mov edx, 2
    mov eax, 8
    syscall
    test rax, rax
    js .read_file_err
    mov [rsp+8], rax
    mov rdi, [rsp]
    xor esi, esi
    xor edx, edx
    mov eax, 8
    syscall
    test rax, rax
    js .read_file_err
    mov r9, [rsp+8]
    add r9, 8
    add r9, 15
    and r9, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r9
    cmp rcx, qword ptr [HEAP_END]
    ja .fs_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rsp+16], rax
    mov rcx, [rsp+8]
    mov [rax], rcx
    mov [rsp+24], rcx
    lea rcx, [rax+8]
    mov [rsp+32], rcx
.read_file_loop:
    mov rdx, [rsp+24]
    test rdx, rdx
    jz .read_file_done
    mov rdi, [rsp]
    mov rsi, [rsp+32]
    xor eax, eax
    syscall
    test rax, rax
    js .read_file_err
    jz .read_file_done
    add [rsp+32], rax
    sub [rsp+24], rax
    jmp .read_file_loop
.read_file_done:
    mov rax, [rsp+16]
    mov rcx, [rsp+8]
    sub rcx, [rsp+24]
    mov [rax], rcx
    mov rdi, [rsp]
    mov eax, 3
    syscall
    mov rax, [rsp+16]
    add rsp, 64
    ret
.read_file_err:
    lea rsi, [rip + .read_file_msg]
    mov edx, offset .read_file_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.read_file_msg:
    .ascii "read_file: cannot read file"
.set .read_file_msg_len, . - .read_file_msg

# pl_write_file(Str* path, Str* content).
.p2align 4
.global pl_write_file
pl_write_file:
    sub rsp, 64
    mov [rsp+40], rsi
    mov r8, [rdi]
    mov r9, r8
    add r9, 1
    add r9, 15
    and r9, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r9
    cmp rcx, qword ptr [HEAP_END]
    ja .fs_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r10, rax
    mov rcx, r8
    lea rsi, [rdi+8]
    mov rdi, r10
    rep movsb
    mov byte ptr [r10+r8], 0
    mov rdi, r10
    mov esi, 577
    mov edx, 0x1a4
    mov eax, 2
    syscall
    test rax, rax
    js .write_file_err
    mov [rsp], rax
    mov r9, [rsp+40]
    mov rcx, [r9]
    mov [rsp+8], rcx
    lea rcx, [r9+8]
    mov [rsp+16], rcx
.write_file_loop:
    mov rdx, [rsp+8]
    test rdx, rdx
    jz .write_file_done
    mov rdi, [rsp]
    mov rsi, [rsp+16]
    mov eax, 1
    syscall
    test rax, rax
    jle .write_file_err
    add [rsp+16], rax
    sub [rsp+8], rax
    jmp .write_file_loop
.write_file_done:
    mov rdi, [rsp]
    mov eax, 3
    syscall
    add rsp, 64
    ret
.write_file_err:
    lea rsi, [rip + .write_file_msg]
    mov edx, offset .write_file_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.write_file_msg:
    .ascii "write_file: cannot write file"
.set .write_file_msg_len, . - .write_file_msg

# pl_file_exists(Str* path) -> Bool.
.p2align 4
.global pl_file_exists
pl_file_exists:
    mov r8, [rdi]
    mov r9, r8
    add r9, 1
    add r9, 15
    and r9, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r9
    cmp rcx, qword ptr [HEAP_END]
    ja .fs_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r10, rax
    mov rcx, r8
    lea rsi, [rdi+8]
    mov rdi, r10
    rep movsb
    mov byte ptr [r10+r8], 0
    mov rdi, r10
    xor esi, esi
    mov eax, 21
    syscall
    test rax, rax
    jnz .file_absent
    mov eax, 1
    ret
.file_absent:
    xor eax, eax
    ret
.fs_oom:
    mov edi, 1
    mov eax, 60
    syscall


# pl_env_get(Str* name) -> Str*; пустая строка, если переменной нет.
.p2align 4
.global pl_env_get
pl_env_get:
    lea r8, [rdi+8]
    mov r9, [rdi]
    mov r10, qword ptr [ENVP]
.env_next:
    mov r11, [r10]
    test r11, r11
    jz .env_missing
    xor ecx, ecx
.env_name_len:
    movzx eax, byte ptr [r11+rcx]
    test al, al
    jz .env_next_entry
    cmp al, '='
    je .env_name_done
    inc rcx
    jmp .env_name_len
.env_name_done:
    cmp rcx, r9
    jne .env_next_entry
    xor edx, edx
.env_cmp:
    cmp rdx, r9
    jae .env_found
    mov al, [r8+rdx]
    cmp al, [r11+rdx]
    jne .env_next_entry
    inc rdx
    jmp .env_cmp
.env_next_entry:
    add r10, 8
    jmp .env_next
.env_found:
    lea rdi, [r11+rcx+1]
    xor ecx, ecx
.env_value_len:
    cmp byte ptr [rdi+rcx], 0
    je .env_value_done
    inc rcx
    jmp .env_value_len
.env_value_done:
    mov r9, rcx
    mov r10, rdi
    mov r11, r9
    add r11, 8
    add r11, 15
    and r11, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r11
    cmp rcx, qword ptr [HEAP_END]
    ja .env_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rax], r9
    lea rdi, [rax+8]
    mov rsi, r10
    mov rcx, r9
    rep movsb
    ret
.env_missing:
    lea rax, [rip + .env_empty]
    ret
.env_oom:
    mov edi, 1
    mov eax, 60
    syscall
.env_empty:
    .quad 0


# pl_signal_handler(sig): сообщение в stderr и exit(128+sig).
.p2align 4
pl_signal_handler:
    mov r12, rdi
    lea rsi, [rip + .signal_msg]
    mov edx, offset .signal_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    lea edi, [r12+128]
    mov eax, 60
    syscall
pl_signal_restorer:
    mov edi, 1
    mov eax, 60
    syscall
.signal_msg:
    .ascii "fatal signal\n"
.set .signal_msg_len, . - .signal_msg

# pl_raise(i64 sig).
.p2align 4
.global pl_raise
pl_raise:
    mov r8, rdi
    mov eax, 39
    syscall
    mov edi, eax
    mov esi, r8d
    mov eax, 62
    syscall
    ret


# pl_sleep(i64 millis).
.p2align 4
.global pl_sleep
pl_sleep:
    sub rsp, 16
    mov rax, rdi
    xor edx, edx
    mov rcx, 1000
    div rcx
    mov [rsp], rax
    imul rdx, rdx, 1000000
    mov [rsp+8], rdx
    mov rdi, rsp
    xor esi, esi
    mov eax, 35
    syscall
    add rsp, 16
    ret


# pl_str_starts(Str*, Str*) -> Bool.
.p2align 4
.global pl_str_starts
pl_str_starts:
    mov r8, [rdi]
    mov r9, [rsi]
    cmp r9, r8
    ja .str_starts_no
    lea r10, [rdi+8]
    lea r11, [rsi+8]
    xor ecx, ecx
.str_starts_loop:
    cmp rcx, r9
    jae .str_starts_yes
    mov al, [r10+rcx]
    cmp al, [r11+rcx]
    jne .str_starts_no
    inc rcx
    jmp .str_starts_loop
.str_starts_yes:
    mov eax, 1
    ret
.str_starts_no:
    xor eax, eax
    ret

# pl_str_ends(Str*, Str*) -> Bool.
.p2align 4
.global pl_str_ends
pl_str_ends:
    mov r8, [rdi]
    mov r9, [rsi]
    cmp r9, r8
    ja .str_ends_no
    mov rdx, r8
    sub rdx, r9
    lea r10, [rdi+8]
    lea r11, [rsi+8]
    xor ecx, ecx
.str_ends_loop:
    cmp rcx, r9
    jae .str_ends_yes
    mov al, [r10+rdx]
    add r10, 1
    cmp al, [r11+rcx]
    jne .str_ends_no
    inc rcx
    jmp .str_ends_loop
.str_ends_yes:
    mov eax, 1
    ret
.str_ends_no:
    xor eax, eax
    ret

# pl_str_trim(Str*) -> Str*.
.p2align 4
.global pl_str_trim
pl_str_trim:
    mov r8, [rdi]
    lea r9, [rdi+8]
    xor r10d, r10d
    mov r11, r8
.str_trim_start:
    cmp r10, r11
    jae .str_trim_ready
    movzx eax, byte ptr [r9+r10]
    cmp al, ' '
    je .str_trim_start_yes
    cmp al, 9
    jb .str_trim_start_no
    cmp al, 13
    jbe .str_trim_start_yes
    jmp .str_trim_start_no
.str_trim_start_yes:
    inc r10
    jmp .str_trim_start
.str_trim_start_no:
.str_trim_end:
    cmp r11, r10
    jbe .str_trim_ready
    movzx eax, byte ptr [r9+r11-1]
    cmp al, ' '
    je .str_trim_end_yes
    cmp al, 9
    jb .str_trim_ready
    cmp al, 13
    ja .str_trim_ready
.str_trim_end_yes:
    dec r11
    jmp .str_trim_end
.str_trim_ready:
    mov r8, r11
    sub r8, r10
    add r10, r9
    mov r9, r8
    add r9, 8
    add r9, 15
    and r9, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r9
    cmp rcx, qword ptr [HEAP_END]
    ja .str_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rax], r8
    lea rdi, [rax+8]
    mov rsi, r10
    mov rcx, r8
    rep movsb
    ret
.str_oom:
    mov edi, 1
    mov eax, 60
    syscall

# pl_parse_int(Str*) -> Int.
.p2align 4
.global pl_parse_int
pl_parse_int:
    mov r8, [rdi]
    lea r9, [rdi+8]
    xor r10d, r10d
.parse_skip_leading:
    cmp r10, r8
    jae .parse_bad
    movzx eax, byte ptr [r9+r10]
    cmp al, ' '
    je .parse_leading_space
    cmp al, 9
    jb .parse_sign
    cmp al, 13
    ja .parse_sign
.parse_leading_space:
    inc r10
    jmp .parse_skip_leading
.parse_sign:
    mov r11d, 1
    cmp al, '-'
    jne .parse_plus
    mov r11d, -1
    inc r10
    jmp .parse_digits_start
.parse_plus:
    cmp al, '+'
    jne .parse_digits_start
    inc r10
.parse_digits_start:
    cmp r10, r8
    jae .parse_bad
    xor eax, eax
.parse_digits:
    cmp r10, r8
    jae .parse_after_digits
    movzx edx, byte ptr [r9+r10]
    cmp dl, '0'
    jb .parse_trailing
    cmp dl, '9'
    ja .parse_trailing
    imul rax, rax, 10
    sub rdx, '0'
    add rax, rdx
    inc r10
    jmp .parse_digits
.parse_trailing:
    cmp r10, r8
    jae .parse_after_digits
    movzx edx, byte ptr [r9+r10]
    cmp dl, ' '
    je .parse_trailing_space
    cmp dl, 9
    jb .parse_bad
    cmp dl, 13
    ja .parse_bad
.parse_trailing_space:
    inc r10
    jmp .parse_trailing
.parse_after_digits:
    cmp r11d, 0
    jg .parse_done
    neg rax
.parse_done:
    ret
.parse_bad:
    lea rsi, [rip + .parse_int_msg]
    mov edx, offset .parse_int_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.parse_int_msg:
    .ascii "parse_int: invalid number\n"
.set .parse_int_msg_len, . - .parse_int_msg


# pl_read_u32(Bytes*, i64 off) -> Int.
.p2align 4
.global pl_read_u32
pl_read_u32:
    mov r8, [rdi]
    cmp rsi, r8
    ja .bytes_range_err
    mov r9, r8
    sub r9, rsi
    cmp r9, 4
    jb .bytes_range_err
    mov eax, [rdi+rsi+8]
    ret

# pl_read_u64(Bytes*, i64 off) -> Int.
.p2align 4
.global pl_read_u64
pl_read_u64:
    mov r8, [rdi]
    cmp rsi, r8
    ja .bytes_range_err
    mov r9, r8
    sub r9, rsi
    cmp r9, 8
    jb .bytes_range_err
    mov rax, [rdi+rsi+8]
    ret

# pl_write_u32(Bytes*, i64 off, i64 value) -> Bytes*.
.p2align 4
.global pl_write_u32
pl_write_u32:
    sub rsp, 16
    mov [rsp], rsi
    mov [rsp+8], rdx
    mov r8, [rdi]
    cmp rsi, r8
    ja .bytes_range_err
    mov r9, r8
    sub r9, rsi
    cmp r9, 4
    jb .bytes_range_err
    mov r10, r8
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .str_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r11, rax
    mov [r11], r8
    lea rsi, [rdi+8]
    lea rdi, [r11+8]
    mov rcx, r8
    rep movsb
    mov r10, [rsp]
    mov edx, [rsp+8]
    mov [r11+8+r10], edx
    mov rax, r11
    add rsp, 16
    ret

# pl_write_u64(Bytes*, i64 off, i64 value) -> Bytes*.
.p2align 4
.global pl_write_u64
pl_write_u64:
    sub rsp, 16
    mov [rsp], rsi
    mov [rsp+8], rdx
    mov r8, [rdi]
    cmp rsi, r8
    ja .bytes_range_err
    mov r9, r8
    sub r9, rsi
    cmp r9, 8
    jb .bytes_range_err
    mov r10, r8
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .str_oom
    mov qword ptr [HEAP_CUR], rcx
    mov r11, rax
    mov [r11], r8
    lea rsi, [rdi+8]
    lea rdi, [r11+8]
    mov rcx, r8
    rep movsb
    mov r10, [rsp]
    mov rdx, [rsp+8]
    mov [r11+8+r10], rdx
    mov rax, r11
    add rsp, 16
    ret
.bytes_range_err:
    lea rsi, [rip + .bytes_range_msg]
    mov edx, offset .bytes_range_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.bytes_range_msg:
    .ascii "bytes: range is out of bounds\n"
.set .bytes_range_msg_len, . - .bytes_range_msg


# pl_elf_is_valid(Bytes*) -> Bool.
.p2align 4
.global pl_elf_is_valid
pl_elf_is_valid:
    mov rax, [rdi]
    cmp rax, 4
    jb .elf_invalid
    cmp byte ptr [rdi+8], 0x7f
    jne .elf_invalid
    cmp byte ptr [rdi+9], 'E'
    jne .elf_invalid
    cmp byte ptr [rdi+10], 'L'
    jne .elf_invalid
    cmp byte ptr [rdi+11], 'F'
    jne .elf_invalid
    mov eax, 1
    ret
.elf_invalid:
    xor eax, eax
    ret

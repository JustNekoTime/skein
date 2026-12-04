# Syscall/runtime-заглушки M4b. Байты встроены в ../src/lib.rs.
# Собирать для сверки:
#   as --64 stubs.s -o stubs.o && objdump -d -Mintel stubs.o
.intel_syntax noprefix
.text

# Адреса runtime-глобалов и heap. ELF-линкер резервирует этот сегмент.
.set HEAP_CUR, 0x01000000
.set HEAP_END, 0x01000008

# _start: rel32 до main патчится ELF-линкером.
.global _start
_start:
    call main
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

# Syscall-заглушки M4a. Байты встроены в ../src/lib.rs.
# Собирать для сверки:
#   as --64 stubs.s -o stubs.o && objdump -d -Mintel stubs.o
.intel_syntax noprefix
.text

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
# Используются только caller-saved регистры.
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

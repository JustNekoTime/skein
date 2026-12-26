# x86-64 syscall/runtime stubs for native Skein ELF output.
# Rebuild the blob and offsets with runtime/gen_offsets.py (requires clang).
.intel_syntax noprefix
.text

# Addresses of runtime globals and the heap. The ELF linker reserves this segment.
.set HEAP_CUR, 0x01000000
.set HEAP_END, 0x01000008
.set TRACE_DEPTH, 0x01000010
.set TRACE_STACK, 0x01000018
.set TRACE_MAX, 4096
.set ENVP, 0x01008018
.set AUXV, 0x01008020
.set TLS_BASE, 0x01008040
.set ARENA_BASE, 0x010080c0
.set ARENA_OFFSET, 0x010080c8
.set TASK_CUR, 0x010080d0
.set TASK_SELF, 0x010080e8
.set TASK_FREE, 0x010080f0
.set HEAP_FREE, 0x010080d8
.set EPOLL_FD, 0x0100e100
.set EPOLL_CACHED_FD, 0x0100e108
.set EPOLL_CACHED_EVENTS, 0x0100e110
.set MAG_BINS, 0x0100e118
.set HEAP_BASE, 0x010080e0
.set TASK_SLOTS, 0x0100c100
.set TASK_MAX, 256
.set SIGACTION, 0x01008080
.set ALTSTACK, 0x010080a0
.set ALTSTACK_MEM, 0x01008100
.set ALTSTACK_SIZE, 16384

# _start: passes argc/argv to __pl_entry; the rel32 is patched by the linker.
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
    xor edi, edi
    mov esi, 0x4000000
    mov edx, 3
    mov r10d, 0x21
    mov r8, -1
    xor r9d, r9d
    mov eax, 9
    syscall
    test rax, rax
    js .arena_fail
    mov qword ptr [ARENA_BASE], rax
    mov qword ptr [rax], 0
    mov qword ptr [rax+8], 0
    mov qword ptr [rax+16], 0
    mov qword ptr [rax+24], 0
    mov r8, rax
    mov rax, 0x800000
    lock xadd qword ptr [r8], rax
    lea rdx, [r8+32]
    add rdx, rax
    mov qword ptr [0x01000000], rdx
    mov qword ptr [HEAP_BASE], rdx
    mov qword ptr [HEAP_FREE], 0
    add rdx, 0x800000
    mov qword ptr [0x01000008], rdx
    jmp .arena_ready
.arena_fail:
    mov qword ptr [ARENA_BASE], 0
.arena_ready:
    mov qword ptr [TASK_FREE], -1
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

# pl_println_int(i64): decimal number + '\n'.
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

# pl_alloc(size) -> ptr: per-task magazine + address-ordered free-list + bump.
.global pl_alloc
pl_alloc:
.Lalloc:
    add rdi, 15
    and rdi, -16
    mov r8, rdi
    cmp r8, 256
    ja .alloc_global
    mov rdx, r8
    shr rdx, 4
    dec rdx
    mov r9d, MAG_BINS
    mov rax, [r9+rdx*8]
    test rax, rax
    jz .alloc_global
    mov rcx, [rax]
    mov [r9+rdx*8], rcx
    ret
.alloc_global:
    mov r9, qword ptr [HEAP_FREE]
    xor r10d, r10d
.alloc_search:
    test r9, r9
    jz .alloc_bump
    mov rax, [r9+8]
    cmp rax, r8
    jb .alloc_next
    jmp .alloc_take
.alloc_next:
    mov r10, r9
    mov r9, [r9]
    jmp .alloc_search
.alloc_take:
    mov rcx, [r9]
    test r10, r10
    jz .alloc_take_head
    mov [r10], rcx
    jmp .alloc_take_unlinked
.alloc_take_head:
    mov qword ptr [HEAP_FREE], rcx
.alloc_take_unlinked:
    mov rdx, r8
    add rdx, 16
    cmp rax, rdx
    jb .alloc_take_whole
    lea rcx, [r9+r8]
    sub rax, r8
    mov rdx, [r9]
    test rdx, rdx
    jz .alloc_take_no_merge
    lea r11, [rcx+rax]
    cmp r11, rdx
    jne .alloc_take_no_merge
    mov r11, [rdx+8]
    add rax, r11
    mov rdx, [rdx]
.alloc_take_no_merge:
    mov [rcx+8], rax
    mov [rcx], rdx
    test r10, r10
    jz .alloc_take_split_head
    mov [r10], rcx
    jmp .alloc_take_whole
.alloc_take_split_head:
    mov qword ptr [HEAP_FREE], rcx
.alloc_take_whole:
    mov rax, r9
    ret
.alloc_bump:
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r8
    cmp rcx, qword ptr [HEAP_END]
    jbe .alloc_bump_ok
    push r8
    call .Lmag_flush
    pop r8
    mov r9, qword ptr [HEAP_FREE]
    xor r10d, r10d
.alloc_retry:
    test r9, r9
    jz .alloc_oom
    mov rax, [r9+8]
    cmp rax, r8
    jb .alloc_retry_next
    jmp .alloc_take
.alloc_retry_next:
    mov r10, r9
    mov r9, [r9]
    jmp .alloc_retry
.alloc_bump_ok:
    mov qword ptr [HEAP_CUR], rcx
    ret
.alloc_oom:
    mov edi, 22
    mov eax, 60
    syscall

# .Lheap_insert(ptr, size): insert a free block into the sorted free-list,
# coalesce with neighbors; return rax=merged ptr, rdx=merged size.
.Lheap_insert:
    mov r9, qword ptr [HEAP_FREE]
    xor r8d, r8d
.insert_find:
    test r9, r9
    jz .insert_found
    cmp r9, rdi
    jae .insert_found
    mov r8, r9
    mov r9, [r9]
    jmp .insert_find
.insert_found:
    test r9, r9
    jz .insert_no_next
    lea rax, [rdi+rsi]
    cmp rax, r9
    jne .insert_no_next
    mov rax, [r9+8]
    add rsi, rax
    mov r9, [r9]
.insert_no_next:
    test r8, r8
    jz .insert_no_prev
    mov rax, [r8+8]
    add rax, r8
    cmp rax, rdi
    jne .insert_no_prev
    add [r8+8], rsi
    mov [r8], r9
    mov rax, r8
    mov rdx, [r8+8]
    ret
.insert_no_prev:
    mov [rdi], r9
    mov [rdi+8], rsi
    test r8, r8
    jz .insert_head
    mov [r8], rdi
    mov rax, rdi
    mov rdx, rsi
    ret
.insert_head:
    mov qword ptr [HEAP_FREE], rdi
    mov rax, rdi
    mov rdx, rsi
    ret

# .Lmag_flush: flush the per-task magazine into the sorted free-list and shrink the top.
.Lmag_flush:
    push rbx
    push r12
    push r13
    mov ebx, MAG_BINS
    xor r12d, r12d
.flush_bin:
    mov r13, [rbx+r12*8]
    test r13, r13
    jz .flush_next
    mov qword ptr [rbx+r12*8], 0
.flush_chain:
    mov rdi, r13
    mov rsi, [r13+8]
    mov r13, [r13]
    call .Lheap_insert
    test r13, r13
    jnz .flush_chain
.flush_next:
    inc r12
    cmp r12, 16
    jb .flush_bin
.flush_trim:
    mov r9, qword ptr [HEAP_FREE]
    xor r10d, r10d
    xor r11d, r11d
.flush_trim_scan:
    test r9, r9
    jz .flush_trim_scan_done
    mov r11, r10
    mov r10, r9
    mov r9, [r9]
    jmp .flush_trim_scan
.flush_trim_scan_done:
    test r10, r10
    jz .flush_done
    mov rax, [r10+8]
    add rax, r10
    cmp rax, qword ptr [HEAP_CUR]
    jne .flush_done
    test r11, r11
    jz .flush_trim_head
    mov qword ptr [r11], 0
    jmp .flush_trim_set
.flush_trim_head:
    mov qword ptr [HEAP_FREE], 0
.flush_trim_set:
    mov qword ptr [HEAP_CUR], r10
    jmp .flush_trim
.flush_done:
    pop r13
    pop r12
    pop rbx
    ret

# pl_free(ptr, size): magazine for small blocks, otherwise a coalescing free-list.
.global pl_free
pl_free:
.Lfree:
    mov rax, qword ptr [HEAP_BASE]
    cmp rdi, rax
    jb .free_done
    mov rcx, qword ptr [HEAP_END]
    cmp rdi, rcx
    jae .free_done
    add rsi, 15
    and rsi, -16
    cmp rsi, 16
    jae .free_size
    mov rsi, 16
.free_size:
    lea rax, [rdi+rsi]
    cmp rax, qword ptr [HEAP_CUR]
    je .free_top
    cmp rsi, 256
    ja .free_global
    mov rdx, rsi
    shr rdx, 4
    dec rdx
    mov r9d, MAG_BINS
    mov r10, [r9+rdx*8]
    xor ecx, ecx
    mov r11, r10
.free_count:
    test r11, r11
    jz .free_cache
    inc ecx
    cmp ecx, 4
    jae .free_global
    mov r11, [r11]
    jmp .free_count
.free_cache:
    mov [rdi], r10
    mov [rdi+8], rsi
    mov [r9+rdx*8], rdi
    ret
.free_top:
    push rdi
    push rsi
    sub rsp, 8
    call .Lmag_flush
    add rsp, 8
    pop rsi
    pop rdi
.free_global:
    call .Lheap_insert
    lea rcx, [rax+rdx]
    cmp rcx, qword ptr [HEAP_CUR]
    jne .free_done
    mov r9, qword ptr [HEAP_FREE]
    xor r8d, r8d
.free_trim_find:
    cmp r9, rax
    je .free_trim_found
    mov r8, r9
    mov r9, [r9]
    jmp .free_trim_find
.free_trim_found:
    mov rcx, [rax]
    test r8, r8
    jz .free_trim_head
    mov [r8], rcx
    jmp .free_trim_set
.free_trim_head:
    mov qword ptr [HEAP_FREE], rcx
.free_trim_set:
    mov qword ptr [HEAP_CUR], rax
.free_done:
    ret

# pl_println_str(Str*): len at [ptr], bytes from ptr+8, then '\n'.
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

# pl_str_concat(a, b) -> a new Str*.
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
    call .Lalloc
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

# pl_list_get(list, index) -> i64; an out-of-bounds access terminates the process.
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

# pl_list_concat(a, b) -> a new list*.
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
    call .Lalloc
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

# pl_args_list(argc, argv) -> [Str]; argv[0] is skipped.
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

# pl_panic(Str*): writes the message to stderr and terminates the process with code 101.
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
    call .Ltrace_dump
    mov edi, 101
    mov eax, 60          # exit
    syscall

# pl_exit(code): immediate process termination.
.global pl_exit
pl_exit:
    mov eax, 60
    syscall


# ---------------------------------------------------------------------
# Native backtrace: shadow stack of active Skein functions.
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
.Ltrace_dump:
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


# pl_list_slice(list, start) -> a new list* with elements [start..].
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


# pl_list_get_safe(list, index) -> i64; 0 when out of bounds.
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


# pl_println_char(codepoint): UTF-8 character + '\n'.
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
    mov [rsp+56], rsi
    lea rdi, [rcx+8]
    call .Lalloc
    mov r8, rax
    mov rcx, [rsp+48]
    mov [r8], rcx
    lea rdi, [r8+8]
    mov rsi, [rsp+56]
    rep movsb
    mov rax, r8
    add rsp, 64
    ret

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
    mov [rsp+8], rsi
    lea rdi, [rcx+8]
    call .Lalloc
    mov r8, rax
    mov rcx, [rsp]
    mov [r8], rcx
    lea rdi, [r8+8]
    mov rsi, [rsp+8]
    rep movsb
    mov rax, r8
    add rsp, 16
    ret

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
    lea rdi, [rcx+8]
    call .Lalloc
    mov r8, rax
    mov rcx, [rsp+32]
    mov [r8], rcx
    lea rdi, [r8+8]
    lea rsi, [rsp]
    rep movsb
    mov rax, r8
    add rsp, 48
    ret

.local .bool_true_data
.bool_true_data:
    .ascii "true"
.local .bool_false_data
.bool_false_data:
    .ascii "false"

# pl_println_float(f64): 6 digits after the decimal point + '\n'.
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
    lea rdi, [rsp+rcx]
.floatstr_trim:
    cmp rcx, 1
    jbe .floatstr_trim_done
    cmp byte ptr [rdi-1], '0'
    jne .floatstr_trim_dot
    dec rdi
    dec rcx
    jmp .floatstr_trim
.floatstr_trim_dot:
    cmp byte ptr [rdi-1], '.'
    jne .floatstr_trim_done
    dec rdi
    dec rcx
.floatstr_trim_done:
    mov [rsp+160], rcx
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
    mov [rsp+88], rsi
    lea rdi, [rcx+8]
    call .Lalloc
    mov r8, rax
    mov rcx, [rsp+72]
    mov [r8], rcx
    lea rdi, [r8+8]
    mov rsi, [rsp+88]
    rep movsb
    mov rax, r8
    add rsp, 96
    ret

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
    sub rsp, 64
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov [rsp+16], rdx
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
    mov [rsp+24], r9
    lea rdi, [r9+8]
    call .Lalloc
    mov r8, rax
    mov r9, [rsp+24]
    mov [r8], r9
    mov rsi, [rsp]
    add rsi, 8
    add rsi, [rsp+8]
    lea rdi, [r8+8]
    mov rcx, r9
    rep movsb
    mov rax, r8
    add rsp, 64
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
    sub rsp, 64
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov [rsp+16], rdx
    mov r8, [rdi]
    mov r9, [rdx]
    mov [rsp+24], r8
    mov [rsp+32], r9
    test rsi, rsi
    js .bytes_patch_err
    cmp rsi, r8
    ja .bytes_patch_err
    mov r10, r8
    sub r10, rsi
    cmp r9, r10
    ja .bytes_patch_err
    lea rdi, [r8+8]
    call .Lalloc
    mov r11, rax
    mov r8, [rsp+24]
    mov [r11], r8
    mov rsi, [rsp]
    add rsi, 8
    lea rdi, [r11+8]
    mov rcx, r8
    rep movsb
    mov rsi, [rsp+16]
    add rsi, 8
    mov rdi, r11
    add rdi, 8
    add rdi, [rsp+8]
    mov rcx, [rsp+32]
    rep movsb
    mov rax, r11
    add rsp, 64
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

# pl_bytes_to_str(Bytes*) -> Str*; validates UTF-8.
.global pl_bytes_to_str
pl_bytes_to_str:
    sub rsp, 32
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
    mov r8, [rdi]
    mov r9, rdi
    mov [rsp], r8
    mov [rsp+8], r9
    lea rdi, [r8+8]
    call .Lalloc
    mov r8, rax
    mov rcx, [rsp]
    mov [r8], rcx
    lea rdi, [r8+8]
    mov rsi, [rsp+8]
    add rsi, 8
    rep movsb
    mov rax, r8
    add rsp, 32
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

# pl_bytes_display(Bytes*) -> Str*; format b"..." with \xNN.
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


# pl_read_file(Str* path) -> Str* (or Bytes*; the layout is the same).
.p2align 4
.global pl_read_file
pl_read_file:
    sub rsp, 128
    mov [rsp+48], rdi
    mov r8, [rdi]
    mov [rsp+56], r8
    lea rdi, [r8+1]
    call .Lalloc
    mov [rsp+64], rax
    mov rcx, [rsp+56]
    add rcx, 1
    add rcx, 15
    and rcx, -16
    mov [rsp+72], rcx
    mov rdi, [rsp+64]
    mov rsi, [rsp+48]
    add rsi, 8
    mov rcx, [rsp+56]
    rep movsb
    mov byte ptr [rdi], 0
    mov rdi, [rsp+64]
    xor esi, esi
    xor edx, edx
    mov eax, 2
    syscall
    test rax, rax
    js .read_file_err
    mov [rsp], rax
    mov rdi, [rsp+64]
    mov rsi, [rsp+72]
    call .Lfree
    mov rdi, [rsp]
    xor esi, esi
    mov edx, 2
    mov eax, 8
    syscall
    test rax, rax
    js .read_file_err
    mov [rsp+8], rax
    mov rcx, qword ptr [HEAP_END]
    sub rcx, qword ptr [HEAP_BASE]
    cmp rax, rcx
    ja .fs_oom
    test rax, rax
    jnz .read_file_mmap
    mov rdi, 16
    call .Lalloc
    mov qword ptr [rax], 0
    mov [rsp+16], rax
    jmp .read_file_close_ret
.read_file_mmap:
    mov r9, rax
    add r9, 4095
    and r9, -4096
    mov [rsp+24], r9
    lea r10, [r9+4096]
    mov [rsp+32], r10
    xor edi, edi
    mov rsi, r10
    mov edx, 3
    mov r10d, 0x22
    mov r8, -1
    xor r9d, r9d
    mov eax, 9
    syscall
    test rax, rax
    js .read_file_err
    mov [rsp+16], rax
    lea rdi, [rax+4096]
    mov rsi, [rsp+24]
    mov edx, 1
    mov r10d, 0x12
    mov r8, [rsp]
    xor r9d, r9d
    mov eax, 9
    syscall
    test rax, rax
    js .read_file_err
    mov r9, [rsp+16]
    mov r10, [rsp+8]
    mov [r9+0xff8], r10
    add r9, 0xff8
    mov [rsp+16], r9
.read_file_close_ret:
    mov rdi, [rsp]
    mov eax, 3
    syscall
    mov rax, [rsp+16]
    add rsp, 128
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

# pl_read_stdin() -> Bytes*: reads fd 0 until EOF.
.p2align 4
.global pl_read_stdin
pl_read_stdin:
    sub rsp, 72
    mov rdi, 65544
    call .Lalloc
    mov [rsp], rax
    mov qword ptr [rsp+8], 0
    mov qword ptr [rsp+16], 65536
.read_loop:
    mov rsi, [rsp]
    add rsi, 8
    add rsi, [rsp+8]
    mov rdx, [rsp+16]
    sub rdx, [rsp+8]
    test rdx, rdx
    jnz .read_syscall
    mov rdi, [rsp+16]
    shl rdi, 1
    mov [rsp+24], rdi
    add rdi, 8
    call .Lalloc
    mov [rsp+32], rax
    mov rsi, [rsp]
    add rsi, 8
    mov rdi, rax
    add rdi, 8
    mov rcx, [rsp+8]
    rep movsb
    mov rdi, [rsp]
    mov rsi, [rsp+16]
    add rsi, 8
    call .Lfree
    mov rax, [rsp+32]
    mov [rsp], rax
    mov rcx, [rsp+24]
    mov [rsp+16], rcx
    jmp .read_loop
.read_syscall:
    xor edi, edi
    xor eax, eax
    syscall
    test rax, rax
    js .read_error
    jz .read_done
    add [rsp+8], rax
    jmp .read_loop
.read_done:
    mov rax, [rsp]
    mov rcx, [rsp+8]
    mov [rax], rcx
    add rsp, 72
    ret
.read_error:
    cmp rax, -4
    je .read_loop
    mov edi, 1
    mov eax, 60
    syscall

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
    mov esi, 65
    mov edx, 0x1a4
    mov eax, 2
    syscall
    test rax, rax
    js .write_file_err
    mov [rsp], rax
    mov r9, [rsp+40]
    mov rcx, [r9]
    mov [rsp+8], rcx
    mov [rsp+24], rcx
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
    mov rsi, [rsp+24]
    mov eax, 77
    syscall
    test rax, rax
    js .write_file_err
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

# pl_append_file(Str* path, Str* content): open/append and write all bytes.
.p2align 4
.global pl_append_file
pl_append_file:
    sub rsp, 96
    mov [rsp+40], rsi
    mov [rsp+48], rdi
    mov r8, [rdi]
    mov [rsp+56], r8
    lea rdi, [r8+1]
    call .Lalloc
    mov [rsp+64], rax
    mov rcx, [rsp+56]
    add rcx, 1
    add rcx, 15
    and rcx, -16
    mov [rsp+72], rcx
    mov rdi, [rsp+64]
    mov rsi, [rsp+48]
    add rsi, 8
    mov rcx, [rsp+56]
    rep movsb
    mov byte ptr [rdi], 0
    mov rdi, [rsp+64]
    mov esi, 1089
    mov edx, 0x1a4
    mov eax, 2
    syscall
    test rax, rax
    js .append_file_err
    mov [rsp], rax
    mov rdi, [rsp+64]
    mov rsi, [rsp+72]
    call .Lfree
    mov r9, [rsp+40]
    mov rcx, [r9]
    mov [rsp+8], rcx
    lea rcx, [r9+8]
    mov [rsp+16], rcx
.append_file_loop:
    mov rdx, [rsp+8]
    test rdx, rdx
    jz .append_file_done
    mov rdi, [rsp]
    mov rsi, [rsp+16]
    mov eax, 1
    syscall
    test rax, rax
    jle .append_file_err
    add [rsp+16], rax
    sub [rsp+8], rax
    jmp .append_file_loop
.append_file_done:
    mov rdi, [rsp]
    mov eax, 3
    syscall
    add rsp, 96
    ret
.append_file_err:
    lea rsi, [rip + .append_file_msg]
    mov edx, offset .append_file_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.append_file_msg:
    .ascii "append: cannot write file"
.set .append_file_msg_len, . - .append_file_msg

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
    # Exit code 1 with no explanation is a dead end for the user: say what
    # happened. Every allocation failure in these stubs lands here, including
    # `read_file`/`read_stdin` of a value larger than the runtime heap.
    lea rsi, [rip + .fs_oom_msg]
    mov edx, offset .fs_oom_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.fs_oom_msg:
    .ascii "out of memory: the runtime heap is exhausted\n"
.set .fs_oom_msg_len, . - .fs_oom_msg


# pl_env_get(Str* name) -> Str*; an empty string if the variable is not set.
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


# pl_signal_handler(sig): message to stderr and exit(128+sig).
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
    xor r12d, r12d
    xor r11d, r11d
.str_trim_scan:
    cmp r10, r8
    jae .str_trim_ready
    lea rdi, [r9+r10]
    mov rsi, r8
    sub rsi, r10
    call .utf8_space
    test eax, eax
    jz .str_trim_content
    add r10, rax
    jmp .str_trim_scan
.str_trim_content:
    test r11, r11
    jnz .str_trim_have_start
    mov r12, r10
.str_trim_have_start:
    movzx eax, byte ptr [r9+r10]
    mov ecx, 1
    cmp al, 0x80
    jb .str_trim_advance
    mov ecx, 2
    cmp al, 0xE0
    jb .str_trim_advance
    mov ecx, 3
    cmp al, 0xF0
    jb .str_trim_advance
    mov ecx, 4
.str_trim_advance:
    add r10, rcx
    mov r11, r10
    jmp .str_trim_scan
.str_trim_ready:
    mov r8, r11
    sub r8, r12
    add r12, r9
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
    mov rsi, r12
    mov rcx, r8
    rep movsb
    ret

# .utf8_space(ptr, remaining) -> 1/2/3 for Unicode whitespace, otherwise 0.
.utf8_space:
    test rsi, rsi
    jz .us_zero
    movzx eax, byte ptr [rdi]
    cmp al, ' '
    je .us_one
    cmp al, 9
    jb .us_zero
    cmp al, 13
    jbe .us_one
    cmp al, 0xC2
    jne .us_e1
    cmp rsi, 2
    jb .us_zero
    movzx edx, byte ptr [rdi+1]
    cmp dl, 0x85
    je .us_two
    cmp dl, 0xA0
    je .us_two
    jmp .us_zero
.us_e1:
    cmp al, 0xE1
    jne .us_e2
    cmp rsi, 3
    jb .us_zero
    cmp byte ptr [rdi+1], 0x9A
    jne .us_zero
    cmp byte ptr [rdi+2], 0x80
    jne .us_zero
    mov eax, 3
    ret
.us_e2:
    cmp al, 0xE2
    jne .us_e3
    cmp rsi, 3
    jb .us_zero
    movzx edx, byte ptr [rdi+1]
    cmp dl, 0x80
    jne .us_e2_81
    movzx ecx, byte ptr [rdi+2]
    cmp cl, 0x80
    jb .us_zero
    cmp cl, 0x8A
    jbe .us_three
    cmp cl, 0xA8
    je .us_three
    cmp cl, 0xA9
    je .us_three
    cmp cl, 0xAF
    je .us_three
    jmp .us_zero
.us_e2_81:
    cmp dl, 0x81
    jne .us_zero
    cmp byte ptr [rdi+2], 0x9F
    jne .us_zero
.us_three:
    mov eax, 3
    ret
.us_e3:
    cmp al, 0xE3
    jne .us_zero
    cmp rsi, 3
    jb .us_zero
    cmp byte ptr [rdi+1], 0x80
    jne .us_zero
    cmp byte ptr [rdi+2], 0x80
    jne .us_zero
    mov eax, 3
    ret
.us_one:
    mov eax, 1
    ret
.us_two:
    mov eax, 2
    ret
.us_zero:
    xor eax, eax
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


# pl_elf_section(Bytes* data, Str* name) -> *[found, offset, size, addr].
# Returns a pointer to 4 u64; found=0 if the section is missing or the ELF is invalid.
.p2align 4
.global pl_elf_section
pl_elf_section:
    push rbx
    push r12
    push r13
    push r14
    push r15
    sub rsp, 64
    mov rbx, rdi
    lea r12, [rsi+8]
    mov r13, [rsi]
    mov rax, [rdi]
    mov [rsp+56], rax
    cmp rax, 64
    jb .elf_section_not_found
    lea rbx, [rdi+8]
    cmp byte ptr [rbx], 0x7f
    jne .elf_section_not_found
    cmp byte ptr [rbx+1], 'E'
    jne .elf_section_not_found
    cmp byte ptr [rbx+2], 'L'
    jne .elf_section_not_found
    cmp byte ptr [rbx+3], 'F'
    jne .elf_section_not_found
    cmp byte ptr [rbx+4], 2
    jne .elf_section_not_found
    cmp byte ptr [rbx+5], 1
    jne .elf_section_not_found
    mov r14, [rbx+0x28]
    movzx eax, word ptr [rbx+0x3A]
    mov [rsp], rax
    cmp rax, 64
    jb .elf_section_not_found
    movzx eax, word ptr [rbx+0x3C]
    mov [rsp+32], rax
    test rax, rax
    jz .elf_section_not_found
    movzx eax, word ptr [rbx+0x3E]
    mov [rsp+8], rax
    cmp rax, [rsp+32]
    jae .elf_section_not_found
    mov rax, [rsp+32]
    imul rax, [rsp]
    jo .elf_section_not_found
    add rax, r14
    jc .elf_section_not_found
    cmp rax, [rsp+56]
    ja .elf_section_not_found
    mov rax, [rsp+8]
    imul rax, [rsp]
    jo .elf_section_not_found
    add rax, r14
    jc .elf_section_not_found
    mov rcx, rax
    add rcx, 64
    jc .elf_section_not_found
    cmp rcx, [rsp+56]
    ja .elf_section_not_found
    lea rsi, [rbx+rax]
    mov rax, [rsi+24]
    mov [rsp+16], rax
    mov rax, [rsi+32]
    mov [rsp+24], rax
    mov rcx, [rsp+16]
    add rcx, [rsp+24]
    jc .elf_section_not_found
    cmp rcx, [rsp+56]
    ja .elf_section_not_found
    xor r15d, r15d
.elf_section_loop:
    cmp r15, [rsp+32]
    jae .elf_section_not_found
    mov rax, r15
    imul rax, [rsp]
    jo .elf_section_not_found
    add rax, r14
    jc .elf_section_not_found
    lea rsi, [rbx+rax]
    mov [rsp+40], rsi
    mov eax, [rsi]
    cmp rax, [rsp+24]
    jae .elf_section_next
    add rax, [rsp+16]
    jc .elf_section_next
    lea rdi, [rbx+rax]
    mov rcx, rdi
    sub rcx, rbx
    cmp rcx, [rsp+56]
    jae .elf_section_next
    xor edx, edx
.elf_section_cmp:
    cmp rdx, r13
    jae .elf_section_name_done
    lea rax, [rcx+rdx]
    cmp rax, [rsp+56]
    jae .elf_section_next
    mov al, [rdi+rdx]
    cmp al, [r12+rdx]
    jne .elf_section_next
    inc rdx
    jmp .elf_section_cmp
.elf_section_name_done:
    lea rax, [rcx+rdx]
    cmp rax, [rsp+56]
    jae .elf_section_next
    cmp byte ptr [rdi+rdx], 0
    jne .elf_section_next
    mov rax, qword ptr [HEAP_CUR]
    lea rcx, [rax+32]
    cmp rcx, qword ptr [HEAP_END]
    ja .elf_section_oom
    mov qword ptr [HEAP_CUR], rcx
    mov qword ptr [rax], 1
    mov rsi, [rsp+40]
    mov rcx, [rsi+24]
    mov [rax+8], rcx
    mov rcx, [rsi+32]
    mov [rax+16], rcx
    mov rcx, [rsi+16]
    mov [rax+24], rcx
    jmp .elf_section_done
.elf_section_next:
    inc r15
    jmp .elf_section_loop
.elf_section_not_found:
    lea rax, [rip + .elf_section_zero]
.elf_section_done:
    add rsp, 64
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.elf_section_oom:
    mov edi, 1
    mov eax, 60
    syscall
.elf_section_zero:
    .quad 0, 0, 0, 0


# pl_str_slice(Str*, i64 start, i64 end) -> Str*.
.p2align 4
.global pl_str_slice
pl_str_slice:
    sub rsp, 64
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov [rsp+16], rdx
    mov r8, [rdi]
    cmp rsi, rdx
    ja .str_slice_err
    cmp rdx, r8
    ja .str_slice_err
    test rsi, rsi
    jz .str_slice_start_ok
    lea rax, [rdi+rsi+8]
    movzx eax, byte ptr [rax]
    and eax, 0xC0
    cmp eax, 0x80
    je .str_slice_err
.str_slice_start_ok:
    cmp rdx, r8
    je .str_slice_end_ok
    lea rax, [rdi+rdx+8]
    movzx eax, byte ptr [rax]
    and eax, 0xC0
    cmp eax, 0x80
    je .str_slice_err
.str_slice_end_ok:
    mov r9, rdx
    sub r9, rsi
    mov [rsp+24], r9
    lea rdi, [r9+8]
    call .Lalloc
    mov r8, rax
    mov r9, [rsp+24]
    mov [r8], r9
    mov rsi, [rsp]
    add rsi, 8
    add rsi, [rsp+8]
    lea rdi, [r8+8]
    mov rcx, r9
    rep movsb
    mov rax, r8
    add rsp, 64
    ret
.str_slice_err:
    lea rsi, [rip + .str_slice_msg]
    mov edx, offset .str_slice_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.str_slice_msg:
    .ascii "slice: range is out of bounds\n"
.set .str_slice_msg_len, . - .str_slice_msg

# pl_str_replace(Str*, Str* from, Str* to) -> Str*.
.p2align 4
.global pl_str_replace
pl_str_replace:
    sub rsp, 64
    mov [rsp], rdi
    mov rax, [rdi]
    mov [rsp+8], rax
    mov [rsp+16], rsi
    mov rax, [rsi]
    mov [rsp+24], rax
    mov [rsp+32], rdx
    mov rax, [rdx]
    mov [rsp+40], rax
    cmp qword ptr [rsp+24], 0
    je .str_replace_empty
    mov rax, [rsp+8]
    cmp rax, [rsp+24]
    jb .str_replace_return
    xor r8d, r8d
    xor r9d, r9d
.str_replace_count:
    mov rax, [rsp+8]
    sub rax, [rsp+24]
    cmp r9, rax
    ja .str_replace_count_done
    xor r10d, r10d
.str_replace_count_cmp:
    cmp r10, [rsp+24]
    jae .str_replace_count_match
    mov rsi, [rsp]
    lea rcx, [r9+r10]
    mov al, [rsi+rcx+8]
    mov rdi, [rsp+16]
    cmp al, [rdi+r10+8]
    jne .str_replace_count_next
    inc r10
    jmp .str_replace_count_cmp
.str_replace_count_match:
    inc r8
    add r9, [rsp+24]
    jmp .str_replace_count
.str_replace_count_next:
    inc r9
    jmp .str_replace_count
.str_replace_count_done:
    mov rax, [rsp+40]
    sub rax, [rsp+24]
    imul rax, r8
    add rax, [rsp+8]
    test rax, rax
    js .str_replace_bad
    mov [rsp+48], rax
    mov rdi, rax
    add rdi, 8
    call .Lalloc
    mov [rsp+56], rax
    mov rdx, [rsp+48]
    mov [rax], rdx
    lea r11, [rax+8]
    xor r8d, r8d
    xor r9d, r9d
.str_replace_copy:
    mov rax, [rsp+8]
    sub rax, [rsp+24]
    cmp r8, rax
    ja .str_replace_tail
    xor r10d, r10d
.str_replace_copy_cmp:
    cmp r10, [rsp+24]
    jae .str_replace_copy_match
    mov rsi, [rsp]
    lea rcx, [r8+r10]
    mov al, [rsi+rcx+8]
    mov rdi, [rsp+16]
    cmp al, [rdi+r10+8]
    jne .str_replace_copy_next
    inc r10
    jmp .str_replace_copy_cmp
.str_replace_copy_match:
    mov rcx, r8
    sub rcx, r9
    mov rsi, [rsp]
    add rsi, r9
    add rsi, 8
    mov rdi, r11
    rep movsb
    mov r11, rdi
    mov rsi, [rsp+32]
    add rsi, 8
    mov rcx, [rsp+40]
    mov rdi, r11
    rep movsb
    mov r11, rdi
    add r8, [rsp+24]
    mov r9, r8
    jmp .str_replace_copy
.str_replace_copy_next:
    inc r8
    jmp .str_replace_copy
.str_replace_tail:
    mov rcx, [rsp+8]
    sub rcx, r9
    mov rsi, [rsp]
    add rsi, r9
    add rsi, 8
    mov rdi, r11
    rep movsb
    mov rax, [rsp+56]
    add rsp, 64
    ret
.str_replace_empty:
    xor r8d, r8d
    xor r9d, r9d
.str_replace_empty_count:
    cmp r9, [rsp+8]
    jae .str_replace_empty_count_done
    mov rsi, [rsp]
    movzx eax, byte ptr [rsi+r9+8]
    mov ecx, 1
    cmp al, 0x80
    jb .str_replace_empty_count_advance
    mov ecx, 2
    cmp al, 0xE0
    jb .str_replace_empty_count_advance
    mov ecx, 3
    cmp al, 0xF0
    jb .str_replace_empty_count_advance
    mov ecx, 4
.str_replace_empty_count_advance:
    add r9, rcx
    inc r8
    jmp .str_replace_empty_count
.str_replace_empty_count_done:
    lea rax, [r8+1]
    imul rax, [rsp+40]
    add rax, [rsp+8]
    mov [rsp+48], rax
    mov rdi, rax
    add rdi, 8
    call .Lalloc
    mov [rsp+56], rax
    mov rdx, rax
    mov rcx, [rsp+48]
    mov [rdx], rcx
    lea r11, [rdx+8]
    mov rsi, [rsp+32]
    add rsi, 8
    mov rcx, [rsp+40]
    mov rdi, r11
    rep movsb
    mov r11, rdi
    xor r9d, r9d
.str_replace_empty_loop:
    cmp r9, [rsp+8]
    jae .str_replace_empty_done
    mov rsi, [rsp]
    movzx eax, byte ptr [rsi+r9+8]
    mov r10, 1
    cmp al, 0x80
    jb .str_replace_empty_copy
    mov r10, 2
    cmp al, 0xE0
    jb .str_replace_empty_copy
    mov r10, 3
    cmp al, 0xF0
    jb .str_replace_empty_copy
    mov r10, 4
.str_replace_empty_copy:
    mov rsi, [rsp]
    add rsi, r9
    add rsi, 8
    mov rdi, r11
    mov rcx, r10
    rep movsb
    mov r11, rdi
    mov rsi, [rsp+32]
    add rsi, 8
    mov rcx, [rsp+40]
    mov rdi, r11
    rep movsb
    mov r11, rdi
    add r9, r10
    jmp .str_replace_empty_loop
.str_replace_empty_done:
    mov rax, [rsp+56]
    add rsp, 64
    ret
.str_replace_return:
    mov rax, [rsp]
    add rsp, 64
    ret
.str_replace_bad:
    mov edi, 1
    mov eax, 60
    syscall


# pl_parse_float(Str*) -> f64.
.p2align 4
.global pl_parse_float
pl_parse_float:
    push rbx
    push r12
    mov r8, [rdi]
    lea r9, [rdi+8]
    xor r10d, r10d
    xor ebx, ebx
    mov esi, 1
.parsef_skip_leading:
    cmp r10, r8
    jae .parsef_err
    movzx eax, byte ptr [r9+r10]
    cmp al, ' '
    je .parsef_leading_space
    cmp al, 9
    jb .parsef_sign
    cmp al, 13
    ja .parsef_sign
.parsef_leading_space:
    inc r10
    jmp .parsef_skip_leading
.parsef_sign:
    mov r11d, 1
    cmp al, '-'
    jne .parsef_plus
    mov r11d, -1
    inc r10
    jmp .parsef_digits
.parsef_plus:
    cmp al, '+'
    jne .parsef_digits
    inc r10
.parsef_digits:
    xor eax, eax
    xor ecx, ecx
    xor edi, edi
.parsef_int_loop:
    cmp r10, r8
    jae .parsef_after_int
    movzx edx, byte ptr [r9+r10]
    cmp dl, '0'
    jb .parsef_after_int
    cmp dl, '9'
    ja .parsef_after_int
    imul rax, rax, 10
    sub rdx, '0'
    add rax, rdx
    inc rdi
    inc r10
    jmp .parsef_int_loop
.parsef_after_int:
    cmp r10, r8
    jae .parsef_check_digits
    cmp byte ptr [r9+r10], '.'
    jne .parsef_check_exp
    inc r10
.parsef_frac_loop:
    cmp r10, r8
    jae .parsef_check_digits
    movzx edx, byte ptr [r9+r10]
    cmp dl, '0'
    jb .parsef_check_digits
    cmp dl, '9'
    ja .parsef_check_digits
    imul rax, rax, 10
    sub rdx, '0'
    add rax, rdx
    inc rcx
    inc rdi
    inc r10
    jmp .parsef_frac_loop
.parsef_check_digits:
    test rdi, rdi
    jz .parsef_err
.parsef_check_exp:
    cmp r10, r8
    jae .parsef_trailing
    movzx edx, byte ptr [r9+r10]
    cmp dl, 'e'
    je .parsef_exp
    cmp dl, 'E'
    jne .parsef_trailing
.parsef_exp:
    inc r10
    mov esi, 1
    cmp r10, r8
    jae .parsef_err
    movzx edx, byte ptr [r9+r10]
    cmp dl, '-'
    jne .parsef_exp_plus
    mov esi, -1
    inc r10
    jmp .parsef_exp_digits
.parsef_exp_plus:
    cmp dl, '+'
    jne .parsef_exp_digits
    inc r10
.parsef_exp_digits:
    xor ebx, ebx
    xor r12d, r12d
.parsef_exp_loop:
    cmp r10, r8
    jae .parsef_exp_done
    movzx edx, byte ptr [r9+r10]
    cmp dl, '0'
    jb .parsef_exp_done
    cmp dl, '9'
    ja .parsef_exp_done
    imul rbx, rbx, 10
    sub rdx, '0'
    add rbx, rdx
    inc r12
    inc r10
    jmp .parsef_exp_loop
.parsef_exp_done:
    test r12, r12
    jz .parsef_err
.parsef_trailing:
    cmp r10, r8
    jae .parsef_convert
    movzx edx, byte ptr [r9+r10]
    cmp dl, ' '
    je .parsef_trailing_space
    cmp dl, 9
    jb .parsef_err
    cmp dl, 13
    ja .parsef_err
.parsef_trailing_space:
    inc r10
    jmp .parsef_trailing
.parsef_convert:
    cvtsi2sd xmm0, rax
    test rcx, rcx
    jz .parsef_exp_apply
.parsef_frac_scale:
    mulsd xmm0, qword ptr [rip + .parsef_tenth]
    dec rcx
    jnz .parsef_frac_scale
.parsef_exp_apply:
    test rbx, rbx
    jz .parsef_sign_apply
    cmp esi, 0
    jl .parsef_exp_negative
.parsef_exp_positive:
    mulsd xmm0, qword ptr [rip + .parsef_ten]
    dec rbx
    jnz .parsef_exp_positive
    jmp .parsef_sign_apply
.parsef_exp_negative:
    mulsd xmm0, qword ptr [rip + .parsef_tenth]
    dec rbx
    jnz .parsef_exp_negative
.parsef_sign_apply:
    cmp r11d, 0
    jg .parsef_done
    mulsd xmm0, qword ptr [rip + .parsef_minus_one]
.parsef_done:
    pop r12
    pop rbx
    ret
.parsef_err:
    lea rsi, [rip + .parse_float_msg]
    mov edx, offset .parse_float_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.parse_float_msg:
    .ascii "parse_float: invalid number\n"
.set .parse_float_msg_len, . - .parse_float_msg
.p2align 3
.parsef_ten:
    .double 10.0
.parsef_tenth:
    .double 0.1
.parsef_minus_one:
    .double -1.0


# pl_fmt_fixed(f64 value, i64 digits) -> Str*.
.p2align 4
.global pl_fmt_fixed
pl_fmt_fixed:
    sub rsp, 160
    cmp rdi, 0
    jge .fmtf_digits_nonneg
    xor edi, edi
.fmtf_digits_nonneg:
    cmp rdi, 18
    jle .fmtf_digits_ok
    mov edi, 18
.fmtf_digits_ok:
    mov [rsp], rdi
    mov rax, rdi
    movsd xmm2, qword ptr [rip + .fmtf_one]
    test rax, rax
    jz .fmtf_scaled
    movsd xmm1, qword ptr [rip + .fmtf_ten]
.fmtf_scale:
    mulsd xmm2, xmm1
    dec rax
    jnz .fmtf_scale
.fmtf_scaled:
    mulsd xmm0, xmm2
    cvtsd2si rax, xmm0
    xor r8d, r8d
    test rax, rax
    jns .fmtf_positive
    mov r8d, 1
    neg rax
.fmtf_positive:
    mov [rsp+8], r8
    lea r9, [rsp+128]
    mov r10, 10
    mov rcx, r9
    test rax, rax
    jnz .fmtf_convert
    dec rcx
    mov byte ptr [rcx], '0'
    jmp .fmtf_digits_done
.fmtf_convert:
    xor edx, edx
    div r10
    add dl, '0'
    dec rcx
    mov [rcx], dl
    test rax, rax
    jnz .fmtf_convert
.fmtf_digits_done:
    mov [rsp+40], r9
    sub qword ptr [rsp+40], rcx
    mov [rsp+48], rcx
    mov rax, [rsp+40]
    mov rdi, [rsp]
    test rdi, rdi
    jz .fmtf_no_pad
    lea rdx, [rdi+1]
    cmp rax, rdx
    jae .fmtf_no_pad
    mov rax, rdx
.fmtf_no_pad:
    mov [rsp+16], rax
    sub rax, rdi
    mov [rsp+24], rax
    mov rax, [rsp+16]
    add rax, [rsp+8]
    cmp qword ptr [rsp], 0
    je .fmtf_len_ready
    inc rax
.fmtf_len_ready:
    mov [rsp+56], rax
    mov rcx, rax
    add rcx, 8
    add rcx, 15
    and rcx, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rcx
    cmp rdx, qword ptr [HEAP_END]
    ja .str_oom
    mov qword ptr [HEAP_CUR], rdx
    mov [rsp+32], rax
    mov rdx, [rsp+56]
    mov [rax], rdx
    lea rdi, [rax+8]
    cmp qword ptr [rsp+8], 0
    je .fmtf_no_sign
    mov byte ptr [rdi], '-'
    inc rdi
.fmtf_no_sign:
    xor ecx, ecx
.fmtf_output_loop:
    cmp rcx, [rsp+16]
    jae .fmtf_output_done
    cmp rcx, [rsp+24]
    jne .fmtf_no_dot
    cmp qword ptr [rsp], 0
    je .fmtf_no_dot
    mov byte ptr [rdi], '.'
    inc rdi
.fmtf_no_dot:
    mov rdx, rcx
    add rdx, [rsp+40]
    sub rdx, [rsp+16]
    test rdx, rdx
    js .fmtf_zero_digit
    cmp rdx, [rsp+40]
    jae .fmtf_zero_digit
    mov rsi, [rsp+48]
    mov al, [rsi+rdx]
    mov [rdi], al
    jmp .fmtf_next_digit
.fmtf_zero_digit:
    mov byte ptr [rdi], '0'
.fmtf_next_digit:
    inc rdi
    inc rcx
    jmp .fmtf_output_loop
.fmtf_output_done:
    mov rax, [rsp+32]
    mov rcx, rdi
    sub rcx, rax
    sub rcx, 8
    mov [rax], rcx
    add rsp, 160
    ret
.p2align 3
.fmtf_one:
    .double 1.0
.fmtf_ten:
    .double 10.0


# pl_str_split(Str*, Str* sep) -> [Str].
.p2align 4
.global pl_str_split
pl_str_split:
    push rbx
    push r12
    push r13
    push r14
    push r15
    sub rsp, 64
    mov rbx, rdi
    add rbx, 8
    mov r12, [rdi]
    mov r13, rsi
    add r13, 8
    mov r14, [rsi]
    test r14, r14
    jz .split_empty_sep
    xor r8d, r8d
    xor r9d, r9d
    cmp r12, r14
    jb .split_count_done
.split_count:
    mov rax, r12
    sub rax, r14
    cmp r9, rax
    ja .split_count_done
    xor r10d, r10d
.split_count_cmp:
    cmp r10, r14
    jae .split_count_match
    lea rcx, [r9+r10]
    mov al, [rbx+rcx]
    cmp al, [r13+r10]
    jne .split_count_next
    inc r10
    jmp .split_count_cmp
.split_count_match:
    inc r8
    add r9, r14
    jmp .split_count
.split_count_next:
    inc r9
    jmp .split_count
.split_count_done:
    inc r8
    mov [rsp], r8
    lea rcx, [r8*8+8]
    add rcx, 15
    and rcx, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rcx
    cmp rdx, qword ptr [HEAP_END]
    ja .split_oom
    mov qword ptr [HEAP_CUR], rdx
    mov r15, rax
    mov r8, [rsp]
    mov [r15], r8
    xor r9d, r9d
    xor r10d, r10d
    xor r11d, r11d
    cmp r12, r14
    jb .split_final
.split_scan:
    mov rax, r12
    sub rax, r14
    cmp r9, rax
    ja .split_final
    xor edx, edx
.split_scan_cmp:
    cmp rdx, r14
    jae .split_scan_match
    lea rcx, [r9+rdx]
    mov al, [rbx+rcx]
    cmp al, [r13+rdx]
    jne .split_scan_next
    inc rdx
    jmp .split_scan_cmp
.split_scan_match:
    lea rdi, [rbx+r10]
    mov rsi, r9
    sub rsi, r10
    call .split_emit
    mov r10, r9
    add r10, r14
    mov r9, r10
    jmp .split_scan
.split_scan_next:
    inc r9
    jmp .split_scan
.split_final:
    lea rdi, [rbx+r10]
    mov rsi, r12
    sub rsi, r10
    call .split_emit
    mov rax, r15
    add rsp, 64
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.split_empty_sep:
    xor r8d, r8d
    xor r9d, r9d
.split_empty_count:
    cmp r9, r12
    jae .split_empty_count_done
    movzx eax, byte ptr [rbx+r9]
    mov ecx, 1
    cmp al, 0x80
    jb .split_empty_count_advance
    mov ecx, 2
    cmp al, 0xE0
    jb .split_empty_count_advance
    mov ecx, 3
    cmp al, 0xF0
    jb .split_empty_count_advance
    mov ecx, 4
.split_empty_count_advance:
    add r9, rcx
    inc r8
    jmp .split_empty_count
.split_empty_count_done:
    add r8, 2
    mov [rsp], r8
    lea rcx, [r8*8+8]
    add rcx, 15
    and rcx, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rcx
    cmp rdx, qword ptr [HEAP_END]
    ja .split_oom
    mov qword ptr [HEAP_CUR], rdx
    mov r15, rax
    mov [r15], r8
    xor r11d, r11d
    mov rdi, rbx
    xor esi, esi
    call .split_emit
    xor r9d, r9d
.split_empty_loop:
    cmp r9, r12
    jae .split_empty_final
    movzx eax, byte ptr [rbx+r9]
    mov r10, 1
    cmp al, 0x80
    jb .split_empty_copy
    mov r10, 2
    cmp al, 0xE0
    jb .split_empty_copy
    mov r10, 3
    cmp al, 0xF0
    jb .split_empty_copy
    mov r10, 4
.split_empty_copy:
    lea rdi, [rbx+r9]
    mov rsi, r10
    call .split_emit
    add r9, r10
    jmp .split_empty_loop
.split_empty_final:
    mov rdi, rbx
    xor esi, esi
    call .split_emit
    mov rax, r15
    add rsp, 64
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.split_emit:
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rsi
    add rcx, 8
    add rcx, 15
    and rcx, -16
    mov rdx, rax
    add rdx, rcx
    cmp rdx, qword ptr [HEAP_END]
    ja .split_oom
    mov qword ptr [HEAP_CUR], rdx
    mov [rax], rsi
    lea rdx, [rax+8]
    mov rcx, rsi
    mov rsi, rdi
    mov rdi, rdx
    rep movsb
    mov [r15+r11*8+8], rax
    inc r11
    ret
.split_oom:
    mov edi, 1
    mov eax, 60
    syscall


# pl_str_split_whitespace(Str*) -> [Str].
.p2align 4
.global pl_str_split_whitespace
pl_str_split_whitespace:
    push rbx
    push r12
    push r13
    push r14
    push r15
    sub rsp, 64
    mov rbx, rdi
    add rbx, 8
    mov r12, [rdi]
    xor r8d, r8d
    xor r9d, r9d
    xor r10d, r10d
.sw_count:
    cmp r9, r12
    jae .sw_count_done
    lea rdi, [rbx+r9]
    mov rsi, r12
    sub rsi, r9
    call .utf8_space
    test eax, eax
    jnz .sw_count_space
    test r10, r10
    jnz .sw_count_content
    inc r8
    mov r10, 1
.sw_count_content:
    movzx eax, byte ptr [rbx+r9]
    mov ecx, 1
    cmp al, 0x80
    jb .sw_count_advance
    mov ecx, 2
    cmp al, 0xE0
    jb .sw_count_advance
    mov ecx, 3
    cmp al, 0xF0
    jb .sw_count_advance
    mov ecx, 4
.sw_count_advance:
    add r9, rcx
    jmp .sw_count
.sw_count_space:
    xor r10d, r10d
    add r9, rax
    jmp .sw_count
.sw_count_done:
    mov rcx, r8
    shl rcx, 3
    add rcx, 8
    add rcx, 15
    and rcx, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rdx, rax
    add rdx, rcx
    cmp rdx, qword ptr [HEAP_END]
    ja .split_oom
    mov qword ptr [HEAP_CUR], rdx
    mov r15, rax
    mov [r15], r8
    xor r9d, r9d
    xor r11d, r11d
.sw_emit_loop:
    cmp r9, r12
    jae .sw_done
.sw_skip:
    cmp r9, r12
    jae .sw_done
    lea rdi, [rbx+r9]
    mov rsi, r12
    sub rsi, r9
    call .utf8_space
    test eax, eax
    jz .sw_word_start
    add r9, rax
    jmp .sw_skip
.sw_word_start:
    mov r10, r9
.sw_find_end:
    cmp r9, r12
    jae .sw_emit
    lea rdi, [rbx+r9]
    mov rsi, r12
    sub rsi, r9
    call .utf8_space
    test eax, eax
    jnz .sw_emit
    movzx eax, byte ptr [rbx+r9]
    mov ecx, 1
    cmp al, 0x80
    jb .sw_find_advance
    mov ecx, 2
    cmp al, 0xE0
    jb .sw_find_advance
    mov ecx, 3
    cmp al, 0xF0
    jb .sw_find_advance
    mov ecx, 4
.sw_find_advance:
    add r9, rcx
    jmp .sw_find_end
.sw_emit:
    lea rdi, [rbx+r10]
    mov rsi, r9
    sub rsi, r10
    call .split_emit
    jmp .sw_emit_loop
.sw_done:
    mov rax, r15
    add rsp, 64
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

# pl_spawn_begin() -> Task* [pid, fd].
.p2align 4
.global pl_spawn_begin
pl_spawn_begin:
    sub rsp, 64
    mov rdx, qword ptr [ARENA_BASE]
    test rdx, rdx
    jz .spawn_err
.spawn_chunk_retry:
    mov rax, [rdx+8]
    test rax, rax
    jz .spawn_chunk_bump
    mov rcx, [rax]
    lock cmpxchg [rdx+8], rcx
    jne .spawn_chunk_retry
    mov [rsp+32], rax
    jmp .spawn_chunk_have
.spawn_chunk_bump:
    mov rax, 0x400000
    lock xadd qword ptr [rdx], rax
    mov rcx, rax
    add rcx, 0x400000
    cmp rcx, 0x3fffff8
    ja .spawn_err
    lea rdx, [rdx+32]
    add rdx, rax
    mov [rsp+32], rdx
.spawn_chunk_have:
    lea rdi, [rsp]
    mov esi, 0x80000
    mov eax, 293
    syscall
    test rax, rax
    js .spawn_err
    mov rdi, 16
    call .Larena_alloc
    mov qword ptr [rax], 0
    mov [rsp+40], rax
    xor edi, edi
    xor esi, esi
    mov eax, 290
    syscall
    test rax, rax
    js .spawn_err
    mov rcx, [rsp+40]
    mov [rcx+8], rax
    mov eax, 57
    syscall
    test rax, rax
    js .spawn_err
    mov [rsp+16], rax
    mov rcx, qword ptr [TASK_FREE]
    cmp rcx, -1
    je .spawn_slot_bump
    mov rax, rcx
    shl rax, 5
    add rax, TASK_SLOTS
    mov rdx, [rax]
    mov qword ptr [TASK_FREE], rdx
    jmp .spawn_slot_have
.spawn_slot_bump:
    mov rcx, qword ptr [TASK_CUR]
    cmp rcx, TASK_MAX
    jae .spawn_err
    mov rax, rcx
    shl rax, 5
    add rax, TASK_SLOTS
    inc rcx
    mov qword ptr [TASK_CUR], rcx
.spawn_slot_have:
    mov [rsp+24], rax
    mov rcx, [rsp+32]
    mov [rax+16], rcx
    mov rcx, [rsp+16]
    mov [rax], rcx
    mov rdx, [rsp+40]
    mov [rax+24], rdx
    test rcx, rcx
    jnz .spawn_parent
    mov rax, [rsp+32]
    mov qword ptr [0x01000000], rax
    mov qword ptr [HEAP_BASE], rax
    mov qword ptr [HEAP_FREE], 0
    add rax, 0x400000
    mov qword ptr [0x01000008], rax
    mov rdi, qword ptr [EPOLL_FD]
    test rdi, rdi
    jz .spawn_child_no_epoll
    mov eax, 3
    syscall
.spawn_child_no_epoll:
    mov qword ptr [EPOLL_FD], 0
    mov qword ptr [EPOLL_CACHED_FD], -1
    mov rdi, MAG_BINS
    xor eax, eax
    mov ecx, 16
.spawn_child_zero_mag:
    mov qword ptr [rdi], 0
    add rdi, 8
    dec ecx
    jnz .spawn_child_zero_mag
    mov edi, [rsp]
    mov eax, 3
    syscall
    mov rax, [rsp+24]
    mov ecx, [rsp+4]
    mov [rax+8], rcx
    mov rax, [rsp+24]
    add rsp, 64
    ret
.spawn_parent:
    mov edi, [rsp+4]
    mov eax, 3
    syscall
    mov rax, [rsp+24]
    mov ecx, [rsp]
    mov [rax+8], rcx
    mov rax, [rsp+24]
    add rsp, 64
    ret
.spawn_err:
    mov edi, 13
    mov eax, 60
    syscall

# pl_task_self(Task*): remember the current task in a per-process global.
.p2align 4
.global pl_task_self
pl_task_self:
    mov qword ptr [TASK_SELF], rdi
    ret

# pl_task_return(Task*, i64 value, i64 kind).
.p2align 4
.global pl_task_return
pl_task_return:
    sub rsp, 32
    mov [rsp], rsi
    mov [rsp+8], rdx
    mov r8, [rdi+8]
    mov rsi, rsp
    add rsi, 8
    mov edx, 8
    mov edi, r8d
    mov eax, 1
    syscall
    cmp rax, 8
    jne .task_return_fail
    mov rax, [rsp+8]
    test rax, rax
    jz .task_return_close
    cmp rax, 2
    ja .task_return_string
    mov rsi, rsp
    mov edx, 8
    mov edi, r8d
    mov eax, 1
    syscall
    cmp rax, 8
    jne .task_return_fail
    jmp .task_return_close
.task_return_string:
    mov rsi, rsp
    mov edx, 8
    mov edi, r8d
    mov eax, 1
    syscall
    cmp rax, 8
    jne .task_return_fail
.task_return_close:
    mov edi, r8d
    mov eax, 3
    syscall
    xor edi, edi
    mov eax, 60
    syscall
.task_return_fail:
    mov edi, 14
    mov eax, 60
    syscall

# pl_task_await(Task*) -> i64.
.p2align 4
.global pl_task_await
pl_task_await:
    sub rsp, 64
    mov [rsp+32], rdi
    mov r8, [rdi+8]
    mov rdi, r8
    mov rsi, rsp
    mov edx, 8
    call .task_read_exact
    mov rax, [rsp]
    test rax, rax
    jz .task_await_unit
    cmp rax, 2
    ja .task_await_string
    mov rdi, r8
    lea rsi, [rsp+8]
    mov edx, 8
    call .task_read_exact
    mov rax, [rsp+8]
    jmp .task_await_finish
.task_await_unit:
    xor eax, eax
    jmp .task_await_finish
.task_await_string:
    mov rdi, r8
    lea rsi, [rsp+8]
    mov edx, 8
    call .task_read_exact
    mov rax, [rsp+8]
.task_await_finish:
    mov [rsp+40], rax
    mov edi, r8d
    mov eax, 3
    syscall
    mov rdi, [rsp+32]
    mov rdi, [rdi]
    test rdi, rdi
    jz .task_await_done
    lea rsi, [rsp+48]
    xor edx, edx
    xor r10d, r10d
    mov eax, 61
    syscall
.task_await_done:
    mov rax, [rsp+40]
    add rsp, 64
    ret
.task_read_exact:
    test rdx, rdx
    jz .task_read_done
.task_read_loop:
    xor eax, eax
    syscall
    test rax, rax
    jz .task_await_eof
    js .task_await_syserr
    add rsi, rax
    sub rdx, rax
    jnz .task_read_loop
.task_read_done:
    ret
.task_await_err:
    mov edi, 15
    mov eax, 60
    syscall
.task_await_eof:
    mov edi, 16
    mov eax, 60
    syscall
.task_await_syserr:
    mov edi, 17
    mov eax, 60
    syscall

# pl_task_cancel(Task*): cooperative flag + short grace period, then SIGTERM.
.p2align 4
.global pl_task_cancel
pl_task_cancel:
    sub rsp, 64
    mov [rsp], rdi
    mov rdi, [rdi+24]
    test rdi, rdi
    jz .task_cancel_kill
    mov qword ptr [rdi], 1
    mov rdi, [rdi+8]
    test rdi, rdi
    jz .task_cancel_poll
    mov qword ptr [rsp+40], 1
    lea rsi, [rsp+40]
    mov edx, 8
    mov eax, 1
    syscall
    mov qword ptr [rsp+8], 20
.task_cancel_poll:
    mov rdi, [rsp]
    mov rdi, [rdi]
    test rdi, rdi
    jz .task_cancel_close
    lea rsi, [rsp+16]
    mov edx, 1
    xor r10d, r10d
    mov eax, 61
    syscall
    test rax, rax
    jg .task_cancel_close
    mov qword ptr [rsp+24], 0
    mov qword ptr [rsp+32], 1000000
    lea rdi, [rsp+24]
    xor esi, esi
    mov eax, 35
    syscall
    dec qword ptr [rsp+8]
    jnz .task_cancel_poll
.task_cancel_kill:
    mov rdi, [rsp]
    mov rdi, [rdi]
    test rdi, rdi
    jz .task_cancel_close
    mov esi, 15
    mov eax, 62
    syscall
    mov rdi, [rsp]
    mov rdi, [rdi]
    lea rsi, [rsp+16]
    xor edx, edx
    xor r10d, r10d
    mov eax, 61
    syscall
.task_cancel_close:
    mov rdi, [rsp]
    mov edi, [rdi+8]
    mov eax, 3
    syscall
    add rsp, 64
    ret


# pl_task_release(Task*): return the heap chunk to the free list.
.p2align 4
.global pl_task_release
pl_task_release:
    sub rsp, 16
    mov [rsp], rdi
    mov r9, [rdi+16]
    test r9, r9
    jz .task_release_done
    mov r8, qword ptr [ARENA_BASE]
    test r8, r8
    jz .task_release_done
.task_release_retry:
    mov rax, [r8+8]
    mov [r9], rax
    lock cmpxchg [r8+8], r9
    jne .task_release_retry
.task_release_done:
    mov rdi, [rsp]
    mov rdi, [rdi+24]
    test rdi, rdi
    jz .task_release_slot
    mov r8, [rdi+8]
    test r8, r8
    jz .task_release_free_block
    mov edi, r8d
    mov eax, 3
    syscall
    mov rdi, [rsp]
    mov rdi, [rdi+24]
.task_release_free_block:
    mov esi, 16
    call .Larena_free
.task_release_slot:
    mov rdi, [rsp]
    mov rax, rdi
    sub rax, TASK_SLOTS
    shr rax, 5
    mov rcx, qword ptr [TASK_FREE]
    mov [rdi], rcx
    mov qword ptr [TASK_FREE], rax
    add rsp, 16
    ret

# pl_heap_clone_str(Str*) -> Str* in the per-process heap.
.p2align 4
.global pl_heap_clone_str
pl_heap_clone_str:
    sub rsp, 32
    mov [rsp], rdi
    mov rax, [rdi]
    mov [rsp+8], rax
    add rax, 8
    add rax, 15
    and rax, -16
    mov rdi, rax
    call .Lalloc
    mov rdi, rax
    mov rcx, [rsp+8]
    mov [rdi], rcx
    lea rdi, [rax+8]
    mov rsi, [rsp]
    lea rsi, [rsi+8]
    rep movsb
    add rsp, 32
    ret

# pl_arena_clone_str(Str*) -> Str* in the shared arena.
.p2align 4
.global pl_arena_clone_str
pl_arena_clone_str:
    sub rsp, 32
    mov [rsp], rdi
    mov rax, [rdi]
    mov [rsp+8], rax
    add rax, 8
    add rax, 15
    and rax, -16
    mov rdi, rax
    call .Larena_alloc
    mov rdi, rax
    mov rcx, [rsp+8]
    mov [rdi], rcx
    lea rdi, [rax+8]
    mov rsi, [rsp]
    lea rsi, [rsi+8]
    rep movsb
    add rsp, 32
    ret

# pl_list_reverse(list) -> list.
.p2align 4
.global pl_list_reverse
pl_list_reverse:
    mov r8, [rdi]
    mov r9, r8
    shl r9, 3
    add r9, 8
    add r9, 15
    and r9, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r9
    cmp rcx, qword ptr [HEAP_END]
    ja .list_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rax], r8
    xor ecx, ecx
.list_reverse_loop:
    cmp rcx, r8
    jae .list_reverse_done
    mov rdx, r8
    sub rdx, rcx
    dec rdx
    mov rsi, [rdi+rdx*8+8]
    mov [rax+rcx*8+8], rsi
    inc rcx
    jmp .list_reverse_loop
.list_reverse_done:
    ret

# pl_list_take(list, n) -> list.
.p2align 4
.global pl_list_take
pl_list_take:
    mov r8, [rdi]
    mov r9, rsi
    test r9, r9
    jns .list_take_nonneg
    xor r9d, r9d
.list_take_nonneg:
    cmp r9, r8
    jbe .list_take_ready
    mov r9, r8
.list_take_ready:
    mov r10, r9
    shl r10, 3
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .list_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rax], r9
    lea rsi, [rdi+8]
    lea rdi, [rax+8]
    mov rcx, r9
    rep movsq
    ret

# pl_list_drop(list, n) -> list.
.p2align 4
.global pl_list_drop
pl_list_drop:
    mov r8, [rdi]
    mov r9, rsi
    test r9, r9
    jns .list_drop_nonneg
    xor r9d, r9d
.list_drop_nonneg:
    cmp r9, r8
    jbe .list_drop_ready
    mov r9, r8
.list_drop_ready:
    mov r10, r8
    sub r10, r9
    mov r11, r10
    shl r11, 3
    add r11, 8
    add r11, 15
    and r11, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r11
    cmp rcx, qword ptr [HEAP_END]
    ja .list_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rax], r10
    lea rsi, [rdi+r9*8+8]
    lea rdi, [rax+8]
    mov rcx, r10
    rep movsq
    ret

# pl_list_push(list, value) -> list.
.p2align 4
.global pl_list_push
pl_list_push:
    sub rsp, 64
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov r8, [rdi]
    mov [rsp+16], r8
    lea r9, [r8+1]
    shl r9, 3
    add r9, 15
    and r9, -16
    mov [rsp+24], r9
    lea rdi, [r8+2]
    shl rdi, 3
    call .Lalloc
    mov [rsp+32], rax
    mov r8, [rsp+16]
    lea r9, [r8+1]
    mov [rax], r9
    mov rsi, [rsp]
    add rsi, 8
    lea rdi, [rax+8]
    mov rcx, r8
    rep movsq
    mov r9, [rsp+8]
    mov [rdi], r9
    mov rdi, [rsp]
    mov rsi, [rsp+24]
    call .Lfree
    mov rax, [rsp+32]
    add rsp, 64
    ret

# pl_list_range(start, end) -> list.
.p2align 4
.global pl_list_range
pl_list_range:
    mov r8, rsi
    sub r8, rdi
    jns .list_range_positive
    xor r8d, r8d
.list_range_positive:
    mov r9, r8
    shl r9, 3
    add r9, 8
    add r9, 15
    and r9, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r9
    cmp rcx, qword ptr [HEAP_END]
    ja .list_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rax], r8
    xor ecx, ecx
.list_range_loop:
    cmp rcx, r8
    jae .list_range_done
    mov rdx, rdi
    add rdx, rcx
    mov [rax+rcx*8+8], rdx
    inc rcx
    jmp .list_range_loop
.list_range_done:
    ret

# pl_list_sum_int(list) -> i64.
.p2align 4
.global pl_list_sum_int
pl_list_sum_int:
    mov rcx, [rdi]
    xor eax, eax
    xor edx, edx
.list_sum_int_loop:
    cmp rdx, rcx
    jae .list_sum_int_done
    add rax, [rdi+rdx*8+8]
    inc rdx
    jmp .list_sum_int_loop
.list_sum_int_done:
    ret

# pl_list_sum_float(list) -> f64.
.p2align 4
.global pl_list_sum_float
pl_list_sum_float:
    mov rcx, [rdi]
    xorpd xmm0, xmm0
    xor edx, edx
.list_sum_float_loop:
    cmp rdx, rcx
    jae .list_sum_float_done
    movsd xmm1, qword ptr [rdi+rdx*8+8]
    addsd xmm0, xmm1
    inc rdx
    jmp .list_sum_float_loop
.list_sum_float_done:
    ret

# pl_str_cmp(a, b) -> -1/0/1.
.p2align 4
.global pl_str_cmp
pl_str_cmp:
    mov r8, [rdi]
    mov r9, [rsi]
    xor rcx, rcx
.list_str_cmp_loop:
    cmp rcx, r8
    jae .list_str_cmp_a_end
    cmp rcx, r9
    jae .list_str_cmp_greater
    mov al, [rdi+rcx+8]
    cmp al, [rsi+rcx+8]
    jb .list_str_cmp_less
    ja .list_str_cmp_greater
    inc rcx
    jmp .list_str_cmp_loop
.list_str_cmp_a_end:
    cmp rcx, r9
    jb .list_str_cmp_less
    xor eax, eax
    ret
.list_str_cmp_less:
    mov rax, -1
    ret
.list_str_cmp_greater:
    mov eax, 1
    ret

# pl_str_chars(Str*) -> [Char].
.p2align 4
.global pl_str_chars
pl_str_chars:
    mov r8, [rdi]
    lea r9, [rdi+8]
    mov r10, r8
    shl r10, 3
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .list_oom
    mov qword ptr [HEAP_CUR], rcx
    xor r10d, r10d
    xor r11d, r11d
.list_chars_loop:
    cmp r10, r8
    jae .list_chars_done
    movzx ecx, byte ptr [r9+r10]
    cmp cl, 0x80
    jb .list_chars_one
    cmp cl, 0xE0
    jb .list_chars_two
    cmp cl, 0xF0
    jb .list_chars_three
    mov edx, ecx
    and edx, 7
    shl edx, 18
    movzx esi, byte ptr [r9+r10+1]
    and esi, 0x3F
    shl esi, 12
    or edx, esi
    movzx esi, byte ptr [r9+r10+2]
    and esi, 0x3F
    shl esi, 6
    or edx, esi
    movzx esi, byte ptr [r9+r10+3]
    and esi, 0x3F
    or edx, esi
    mov [rax+r11*8+8], rdx
    inc r11
    add r10, 4
    jmp .list_chars_loop
.list_chars_three:
    mov edx, ecx
    and edx, 0x0F
    shl edx, 12
    movzx esi, byte ptr [r9+r10+1]
    and esi, 0x3F
    shl esi, 6
    or edx, esi
    movzx esi, byte ptr [r9+r10+2]
    and esi, 0x3F
    or edx, esi
    mov [rax+r11*8+8], rdx
    inc r11
    add r10, 3
    jmp .list_chars_loop
.list_chars_two:
    mov edx, ecx
    and edx, 0x1F
    shl edx, 6
    movzx esi, byte ptr [r9+r10+1]
    and esi, 0x3F
    or edx, esi
    mov [rax+r11*8+8], rdx
    inc r11
    add r10, 2
    jmp .list_chars_loop
.list_chars_one:
    mov [rax+r11*8+8], rcx
    inc r11
    inc r10
    jmp .list_chars_loop
.list_chars_done:
    mov [rax], r11
    ret

# pl_str_join([Str], Str*) -> Str*.
.p2align 4
.global pl_str_join
pl_str_join:
    sub rsp, 64
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov rax, [rdi]
    mov [rsp+16], rax
    mov rax, [rsi]
    mov [rsp+24], rax
    xor r8d, r8d
    xor r9d, r9d
.list_join_size:
    cmp r8, [rsp+16]
    jae .list_join_size_done
    mov rax, [rsp]
    mov rcx, [rax+r8*8+8]
    add r9, [rcx]
    inc r8
    jmp .list_join_size
.list_join_size_done:
    mov rcx, [rsp+16]
    test rcx, rcx
    jz .list_join_alloc
    dec rcx
    imul rcx, [rsp+24]
    add r9, rcx
.list_join_alloc:
    mov r10, r9
    add r10, 8
    add r10, 15
    and r10, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r10
    cmp rcx, qword ptr [HEAP_END]
    ja .list_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rsp+32], rax
    mov [rax], r9
    lea rcx, [rax+8]
    mov [rsp+40], rcx
    xor r8d, r8d
.list_join_copy:
    cmp r8, [rsp+16]
    jae .list_join_done
    test r8, r8
    jz .list_join_item
    mov rsi, [rsp+8]
    add rsi, 8
    mov rcx, [rsp+24]
    mov rdi, [rsp+40]
    rep movsb
    mov [rsp+40], rdi
.list_join_item:
    mov rax, [rsp]
    mov rax, [rax+r8*8+8]
    mov rcx, [rax]
    lea rsi, [rax+8]
    mov rdi, [rsp+40]
    rep movsb
    mov [rsp+40], rdi
    inc r8
    jmp .list_join_copy
.list_join_done:
    mov rax, [rsp+32]
    add rsp, 64
    ret

.list_oom:
    mov edi, 1
    mov eax, 60
    syscall


# pl_str_find(Str*, start, byte) -> index or -1.
.p2align 4
.global pl_str_find
pl_str_find:
    mov r8, [rdi]
    mov rax, -1
    test rsi, rsi
    js .str_find_done
    cmp rsi, r8
    jae .str_find_done
    lea r9, [rdi+8]
.str_find_loop:
    cmp rsi, r8
    jae .str_find_done
    movzx ecx, byte ptr [r9+rsi]
    cmp ecx, edx
    je .str_find_found
    inc rsi
    jmp .str_find_loop
.str_find_found:
    mov rax, rsi
.str_find_done:
    ret


# ---- TCP (Linux syscalls, IPv4) ----

# pl_tcp_listen(Str* "a.b.c.d:port") -> fd.
.p2align 4
.global pl_tcp_listen
pl_tcp_listen:
    sub rsp, 64
    mov qword ptr [rsp], 0
    mov qword ptr [rsp+8], 0
    mov word ptr [rsp], 2
    mov r8, [rdi]
    lea r9, [rdi+8]
    xor rcx, rcx
.tcp_listen_colon:
    cmp rcx, r8
    jae .tcp_err
    cmp byte ptr [r9+rcx], 58
    je .tcp_listen_host
    inc rcx
    jmp .tcp_listen_colon
.tcp_listen_host:
    mov [rsp+32], rcx
    lea rax, [rcx+1]
    mov [rsp+40], rax
    test rcx, rcx
    jz .tcp_listen_port
    xor eax, eax
    xor edx, edx
    xor r10d, r10d
    xor r11d, r11d
.tcp_host_loop:
    cmp r11, [rsp+32]
    jae .tcp_host_end
    movzx ebx, byte ptr [r9+r11]
    cmp bl, 46
    je .tcp_host_dot
    sub bl, 48
    cmp bl, 9
    ja .tcp_err
    imul r10d, r10d, 10
    movzx ebx, bl
    add r10d, ebx
    inc r11
    jmp .tcp_host_loop
.tcp_host_dot:
    cmp edx, 3
    jae .tcp_err
    mov ecx, edx
    shl ecx, 3
    shl r10d, cl
    or eax, r10d
    xor r10d, r10d
    inc edx
    inc r11
    jmp .tcp_host_loop
.tcp_host_end:
    cmp edx, 3
    jne .tcp_err
    shl r10d, 24
    or eax, r10d
    mov dword ptr [rsp+4], eax
.tcp_listen_port:
    mov r11, [rsp+40]
    xor r10d, r10d
.tcp_port_loop:
    cmp r11, r8
    jae .tcp_port_end
    movzx ebx, byte ptr [r9+r11]
    sub bl, 48
    cmp bl, 9
    ja .tcp_err
    imul r10d, r10d, 10
    movzx ebx, bl
    add r10d, ebx
    cmp r10d, 65535
    ja .tcp_err
    inc r11
    jmp .tcp_port_loop
.tcp_port_end:
    mov eax, r10d
    rol ax, 8
    mov word ptr [rsp+2], ax
    mov eax, 41
    mov edi, 2
    mov esi, 1
    xor edx, edx
    syscall
    test rax, rax
    js .tcp_err
    mov [rsp+16], rax
    mov dword ptr [rsp+24], 1
    mov edi, eax
    mov esi, 1
    mov edx, 2
    lea r10, [rsp+24]
    mov r8d, 4
    mov eax, 54
    syscall
    mov edi, [rsp+16]
    lea rsi, [rsp]
    mov edx, 16
    mov eax, 49
    syscall
    test rax, rax
    js .tcp_err
    mov edi, [rsp+16]
    mov esi, 128
    mov eax, 50
    syscall
    test rax, rax
    js .tcp_err
    mov rax, [rsp+16]
    add rsp, 64
    ret

# pl_tcp_wait(fd, events): shared epoll reactor + cancel flag check.
.p2align 4
.global pl_tcp_wait
pl_tcp_wait:
.Ltcp_wait:
    mov rax, qword ptr [TASK_SELF]
    test rax, rax
    jz .tcp_wait_ok
    mov r8, [rax+24]
    test r8, r8
    jz .tcp_wait_ok
    cmp qword ptr [r8], 0
    jne .tcp_wait_cancel_direct
    sub rsp, 128
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov [rsp+16], r8
    mov rax, [r8+8]
    mov [rsp+32], rax
    mov r9, qword ptr [EPOLL_FD]
    test r9, r9
    jnz .tcp_wait_have_epoll
    xor edi, edi
    mov eax, 291
    syscall
    test rax, rax
    js .tcp_wait_fallback
    mov qword ptr [EPOLL_FD], rax
    mov qword ptr [EPOLL_CACHED_FD], -1
    mov r9, rax
    mov rdx, [rsp+32]
    test rdx, rdx
    jz .tcp_wait_have_epoll
    mov rdi, r9
    mov esi, 1
    lea r10, [rsp+96]
    mov dword ptr [r10], 1
    mov qword ptr [r10+4], 0
    mov eax, 233
    syscall
    test rax, rax
    jns .tcp_wait_have_epoll
    mov r8, [rsp+16]
    mov qword ptr [r8+8], 0
    mov qword ptr [rsp+32], 0
.tcp_wait_have_epoll:
    mov [rsp+24], r9
    mov eax, [rsp+8]
    mov [rsp+48], eax
    mov rdi, [rsp]
    mov [rsp+52], rdi
    cmp qword ptr [EPOLL_CACHED_FD], -1
    je .tcp_wait_add
    mov rdi, [rsp+24]
    mov esi, 3
    mov rdx, [rsp]
    lea r10, [rsp+48]
    mov eax, 233
    syscall
    test rax, rax
    jns .tcp_wait_registered
.tcp_wait_add:
    cmp qword ptr [EPOLL_CACHED_FD], -1
    je .tcp_wait_do_add
    mov rdi, [rsp+24]
    mov esi, 2
    mov rdx, qword ptr [EPOLL_CACHED_FD]
    xor r10d, r10d
    mov eax, 233
    syscall
.tcp_wait_do_add:
    mov rdi, [rsp+24]
    mov esi, 1
    mov rdx, [rsp]
    lea r10, [rsp+48]
    mov eax, 233
    syscall
    test rax, rax
    js .tcp_wait_fallback
.tcp_wait_registered:
    mov rax, [rsp]
    mov qword ptr [EPOLL_CACHED_FD], rax
    mov eax, [rsp+8]
    mov qword ptr [EPOLL_CACHED_EVENTS], rax
.tcp_wait_loop:
    mov r8, [rsp+16]
    cmp qword ptr [r8], 0
    jne .tcp_wait_cancel
    mov rdi, [rsp+24]
    lea rsi, [rsp+64]
    mov edx, 2
    mov r10d, 1000
    cmp qword ptr [rsp+32], 0
    jne .tcp_wait_timeout
    mov r10d, 5
.tcp_wait_timeout:
    mov eax, 232
    syscall
    test rax, rax
    jg .tcp_wait_ready
    jl .tcp_wait_check
    jmp .tcp_wait_loop
.tcp_wait_check:
    cmp rax, -4
    je .tcp_wait_loop
    jmp .tcp_wait_ready
.tcp_wait_ready:
    cmp qword ptr [rsp+68], 0
    jne .tcp_wait_return
    mov r8, [rsp+16]
    cmp qword ptr [r8], 0
    jne .tcp_wait_cancel
    jmp .tcp_wait_loop
.tcp_wait_return:
    add rsp, 128
.tcp_wait_ok:
    xor eax, eax
    ret
.tcp_wait_fallback:
    add rsp, 128
    xor eax, eax
    ret
.tcp_wait_cancel:
    add rsp, 128
.tcp_wait_cancel_direct:
    xor edi, edi
    mov eax, 60
    syscall

# pl_tcp_accept(fd) -> stream fd.
.p2align 4
.global pl_tcp_accept
pl_tcp_accept:
    sub rsp, 16
    mov [rsp], rdi
    mov esi, 1
    call .Ltcp_wait
    mov rdi, [rsp]
    add rsp, 16
    xor esi, esi
    xor edx, edx
    mov eax, 43
    syscall
    test rax, rax
    js .tcp_err
    ret

# pl_tcp_accept_opt(fd) -> fd or -1 on EAGAIN.
.p2align 4
.global pl_tcp_accept_opt
pl_tcp_accept_opt:
    xor esi, esi
    xor edx, edx
    mov eax, 43
    syscall
    test rax, rax
    jns .tcp_accept_opt_done
    cmp rax, -11
    je .tcp_accept_opt_none
    jmp .tcp_err
.tcp_accept_opt_none:
    mov rax, -1
.tcp_accept_opt_done:
    ret

# .tcp_make_str(src=rsi, len=rdx) -> Str*.
.p2align 4
.tcp_make_str:
    mov r8, rdx
    add r8, 8
    add r8, 15
    and r8, -16
    mov rax, qword ptr [HEAP_CUR]
    mov rcx, rax
    add rcx, r8
    cmp rcx, qword ptr [HEAP_END]
    ja .tcp_oom
    mov qword ptr [HEAP_CUR], rcx
    mov [rax], rdx
    lea rdi, [rax+8]
    mov rcx, rdx
    rep movsb
    ret
.tcp_oom:
    lea rsi, [rip + .tcp_oom_msg]
    mov edx, offset .tcp_oom_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall

# pl_tcp_read(fd) -> Str* (up to 4096 bytes).
.p2align 4
.global pl_tcp_read
pl_tcp_read:
    sub rsp, 4128
    mov [rsp+4096], rdi
    mov rdi, [rsp+4096]
    mov esi, 1
    call .Ltcp_wait
    mov rdi, [rsp+4096]
    mov rsi, rsp
    mov edx, 4096
    xor eax, eax
    syscall
    test rax, rax
    js .tcp_err
    mov rdx, rax
    mov rsi, rsp
    call .tcp_make_str
    add rsp, 4128
    ret

# pl_tcp_read_opt(fd) -> Str* or 0 on EAGAIN.
.p2align 4
.global pl_tcp_read_opt
pl_tcp_read_opt:
    sub rsp, 4128
    mov rsi, rsp
    mov edx, 4096
    xor eax, eax
    syscall
    test rax, rax
    jns .tcp_read_opt_ok
    cmp rax, -11
    je .tcp_read_opt_none
    jmp .tcp_err
.tcp_read_opt_none:
    xor eax, eax
    add rsp, 4128
    ret
.tcp_read_opt_ok:
    mov rdx, rax
    mov rsi, rsp
    call .tcp_make_str
    add rsp, 4128
    ret

# pl_tcp_read_line(fd) -> Str* (up to '\n' or EOF).
.p2align 4
.global pl_tcp_read_line
pl_tcp_read_line:
    sub rsp, 4128
    mov [rsp+4096], rdi
    xor r10, r10
.tcp_line_loop:
    cmp r10, 4096
    jae .tcp_line_done
    mov [rsp+4104], r10
    mov rdi, [rsp+4096]
    mov esi, 1
    call .Ltcp_wait
    mov r10, [rsp+4104]
    mov rdi, [rsp+4096]
    lea rsi, [rsp+r10]
    mov edx, 1
    xor eax, eax
    syscall
    test rax, rax
    js .tcp_err
    jz .tcp_line_done
    inc r10
    cmp byte ptr [rsp+r10-1], 10
    jne .tcp_line_loop
.tcp_line_done:
    mov rdx, r10
    mov rsi, rsp
    call .tcp_make_str
    add rsp, 4128
    ret

# pl_tcp_write(fd, Str*).
.p2align 4
.global pl_tcp_write
pl_tcp_write:
    sub rsp, 64
    mov [rsp], rdi
    mov rax, [rsi]
    lea rdx, [rsi+8]
    mov [rsp+8], rdx
    mov [rsp+16], rax
.tcp_write_loop:
    mov rdx, [rsp+16]
    test rdx, rdx
    jz .tcp_write_done
    mov rdi, [rsp]
    mov esi, 4
    call .Ltcp_wait
    mov rdi, [rsp]
    mov rsi, [rsp+8]
    mov rdx, [rsp+16]
    mov eax, 1
    syscall
    test rax, rax
    js .tcp_err
    add [rsp+8], rax
    sub [rsp+16], rax
    jmp .tcp_write_loop
.tcp_write_done:
    add rsp, 64
    ret

# .tcp_append_num(eax=value, rdi=dest) -> rdi advanced.
.p2align 4
.tcp_append_num:
    sub rsp, 32
    xor ecx, ecx
    mov r9d, 10
.tcp_num_div:
    xor edx, edx
    div r9d
    add dl, 48
    mov [rsp+rcx], dl
    inc ecx
    test eax, eax
    jnz .tcp_num_div
.tcp_num_write:
    dec ecx
    mov dl, [rsp+rcx]
    mov [rdi], dl
    inc rdi
    test ecx, ecx
    jnz .tcp_num_write
    add rsp, 32
    ret

# pl_tcp_local_addr(fd) -> Str* "a.b.c.d:port".
.p2align 4
.global pl_tcp_local_addr
pl_tcp_local_addr:
    sub rsp, 128
    mov qword ptr [rsp+16], 16
    lea rsi, [rsp]
    lea rdx, [rsp+16]
    mov eax, 51
    syscall
    test rax, rax
    js .tcp_err
    lea rdi, [rsp+32]
    movzx eax, byte ptr [rsp+4]
    call .tcp_append_num
    mov byte ptr [rdi], 46
    inc rdi
    movzx eax, byte ptr [rsp+5]
    call .tcp_append_num
    mov byte ptr [rdi], 46
    inc rdi
    movzx eax, byte ptr [rsp+6]
    call .tcp_append_num
    mov byte ptr [rdi], 46
    inc rdi
    movzx eax, byte ptr [rsp+7]
    call .tcp_append_num
    mov byte ptr [rdi], 58
    inc rdi
    movzx eax, byte ptr [rsp+2]
    shl eax, 8
    movzx ecx, byte ptr [rsp+3]
    or eax, ecx
    call .tcp_append_num
    lea rsi, [rsp+32]
    mov rdx, rdi
    sub rdx, rsi
    call .tcp_make_str
    add rsp, 128
    ret

# pl_tcp_close(fd).
.p2align 4
.global pl_tcp_close
pl_tcp_close:
    mov eax, 3
    syscall
    xor eax, eax
    ret

# pl_tcp_nonblocking(fd, flag).
.p2align 4
.global pl_tcp_nonblocking
pl_tcp_nonblocking:
    sub rsp, 32
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov esi, 3
    mov eax, 72
    syscall
    test rax, rax
    js .tcp_err
    mov rdx, rax
    cmp qword ptr [rsp+8], 0
    je .tcp_nonblock_off
    or rdx, 0x800
    jmp .tcp_nonblock_set
.tcp_nonblock_off:
    and rdx, -2049
.tcp_nonblock_set:
    mov rdi, [rsp]
    mov esi, 4
    mov eax, 72
    syscall
    test rax, rax
    js .tcp_err
    add rsp, 32
    xor eax, eax
    ret

.tcp_err:
    lea rsi, [rip + .tcp_err_msg]
    mov edx, offset .tcp_err_msg_len
    mov edi, 2
    mov eax, 1
    syscall
    mov edi, 1
    mov eax, 60
    syscall
.tcp_err_msg:
    .ascii "tcp: syscall failed\n"
.set .tcp_err_msg_len, . - .tcp_err_msg
.tcp_oom_msg:
    .ascii "tcp: out of memory\n"
.set .tcp_oom_msg_len, . - .tcp_oom_msg


# ---- Shared memory primitives (fork-based tasks) ----

# pl_arena_alloc(size) -> shared ptr (lock + small free-list + bump).
.p2align 4
.global pl_arena_alloc
pl_arena_alloc:
.Larena_alloc:
    add rdi, 15
    and rdi, -16
    mov r8, qword ptr [ARENA_BASE]
    test r8, r8
    jz .shared_err
    mov r9, rdi
.arena_lock:
    mov eax, 1
    lock xchg [r8+16], eax
    test eax, eax
    jz .arena_locked
    pause
    jmp .arena_lock
.arena_locked:
    mov r10, [r8+24]
    xor r11d, r11d
.arena_search:
    test r10, r10
    jz .arena_bump
    mov rax, [r10+8]
    cmp rax, r9
    jb .arena_next
    mov rcx, [r10]
    test r11, r11
    jz .arena_head
    mov [r11], rcx
    jmp .arena_unlinked
.arena_head:
    mov [r8+24], rcx
.arena_unlinked:
    mov rdx, r9
    add rdx, 16
    cmp rax, rdx
    jb .arena_return
    lea rcx, [r10+r9]
    sub rax, r9
    mov [rcx+8], rax
    mov rdx, [r8+24]
    mov [rcx], rdx
    mov [r8+24], rcx
.arena_return:
    mov qword ptr [r8+16], 0
    mov rax, r10
    ret
.arena_next:
    mov r11, r10
    mov r10, [r10]
    jmp .arena_search
.arena_bump:
    mov rax, [r8]
    mov rcx, rax
    add rcx, r9
    cmp rcx, 0x3fffff8
    ja .arena_alloc_fail
    mov [r8], rcx
    add rax, r8
    add rax, 32
    mov qword ptr [r8+16], 0
    ret
.arena_alloc_fail:
    mov qword ptr [r8+16], 0
    jmp .shared_err

# pl_arena_free(ptr, size): return the block to the small free-list with top-rewind.
.p2align 4
.global pl_arena_free
pl_arena_free:
.Larena_free:
    add rsi, 15
    and rsi, -16
    mov r8, qword ptr [ARENA_BASE]
    test r8, r8
    jz .arena_free_done
    lea rax, [r8+32]
    cmp rdi, rax
    jb .arena_free_done
    lea rax, [r8+0x4000000]
    cmp rdi, rax
    jae .arena_free_done
.arena_free_lock:
    mov eax, 1
    lock xchg [r8+16], eax
    test eax, eax
    jz .arena_free_locked
    pause
    jmp .arena_free_lock
.arena_free_locked:
    mov rax, [r8]
    add rax, r8
    add rax, 32
    lea rcx, [rdi+rsi]
    cmp rcx, rax
    jne .arena_free_push
.arena_free_rewind:
    mov rax, rdi
    sub rax, r8
    sub rax, 32
    mov [r8], rax
    mov r10, [r8+24]
    xor r11d, r11d
.arena_free_scan:
    test r10, r10
    jz .arena_free_unlock
    mov rax, [r10+8]
    lea rcx, [r10+rax]
    cmp rcx, rdi
    je .arena_free_merge
    mov r11, r10
    mov r10, [r10]
    jmp .arena_free_scan
.arena_free_merge:
    mov rcx, [r10]
    test r11, r11
    jz .arena_free_merge_head
    mov [r11], rcx
    jmp .arena_free_merged
.arena_free_merge_head:
    mov [r8+24], rcx
.arena_free_merged:
    mov rdi, r10
    mov rsi, [r10+8]
    jmp .arena_free_rewind
.arena_free_push:
    mov rax, [r8+24]
    mov [rdi], rax
    mov [rdi+8], rsi
    mov [r8+24], rdi
.arena_free_unlock:
    mov qword ptr [r8+16], 0
.arena_free_done:
    ret

# pl_shared_new(value) -> Shared*.
.p2align 4
.global pl_shared_new
pl_shared_new:
    push rdi
    mov rdi, 16
    call .Larena_alloc
    pop rdi
    mov [rax], rdi
    mov qword ptr [rax+8], 1
    ret

# pl_shared_get(Shared*) -> value.
.p2align 4
.global pl_shared_get
pl_shared_get:
    mov rax, [rdi]
    ret

# pl_mutex_new(value) -> Mutex* [lock, value].
.p2align 4
.global pl_mutex_new
pl_mutex_new:
    push rdi
    mov rdi, 24
    call .Larena_alloc
    pop rdi
    mov qword ptr [rax], 0
    mov [rax+8], rdi
    mov qword ptr [rax+16], 1
    ret

# pl_mutex_lock(Mutex*).
.p2align 4
.global pl_mutex_lock
pl_mutex_lock:
.Lmutex_lock:
    mov esi, 1
.shared_lock_retry:
    xor eax, eax
    lock cmpxchg [rdi], esi
    je .shared_lock_done
    pause
    jmp .shared_lock_retry
.shared_lock_done:
    ret

# pl_mutex_unlock(Mutex*).
.p2align 4
.global pl_mutex_unlock
pl_mutex_unlock:
.Lmutex_unlock:
    mov dword ptr [rdi], 0
    ret

# pl_mutex_get(Mutex*) -> value.
.p2align 4
.global pl_mutex_get
pl_mutex_get:
    push rdi
    call .Lmutex_lock
    pop rdi
    mov rax, [rdi+8]
    call .Lmutex_unlock
    ret

# pl_mutex_set(Mutex*, value).
.p2align 4
.global pl_mutex_set
pl_mutex_set:
    push rdi
    push rsi
    call .Lmutex_lock
    pop rsi
    pop rdi
    mov [rdi+8], rsi
    call .Lmutex_unlock
    ret

# pl_chan_new() -> Chan* [lock, head, tail, cap, slots...].
.p2align 4
.global pl_chan_new
pl_chan_new:
    mov rdi, 560
    call .Larena_alloc
    mov qword ptr [rax], 0
    mov qword ptr [rax+8], 0
    mov qword ptr [rax+16], 0
    mov qword ptr [rax+24], 64
    mov qword ptr [rax+544], 1
    ret

# pl_chan_send(Chan*, value).
.p2align 4
.global pl_chan_send
pl_chan_send:
    sub rsp, 32
    mov [rsp], rdi
    mov [rsp+8], rsi
    mov rdi, [rsp]
    call .Lmutex_lock
    mov rdi, [rsp]
    mov rax, [rdi+16]
    mov rcx, rax
    and rcx, 63
    mov rsi, [rsp+8]
    mov [rdi+rcx*8+32], rsi
    inc rax
    mov [rdi+16], rax
    call .Lmutex_unlock
    add rsp, 32
    ret

# pl_chan_recv(Chan*) -> value.
.p2align 4
.global pl_chan_recv
pl_chan_recv:
    sub rsp, 32
    mov [rsp], rdi
.shared_recv_loop:
    mov rdi, [rsp]
    call .Lmutex_lock
    mov rdi, [rsp]
    mov rax, [rdi+8]
    cmp rax, [rdi+16]
    jne .shared_recv_have
    call .Lmutex_unlock
    mov eax, 24
    syscall
    jmp .shared_recv_loop
.shared_recv_have:
    mov rcx, rax
    and rcx, 63
    mov rdx, [rdi+rcx*8+32]
    inc rax
    mov [rdi+8], rax
    mov [rsp+8], rdx
    call .Lmutex_unlock
    mov rax, [rsp+8]
    add rsp, 32
    ret

.shared_err:
    mov edi, 21
    mov eax, 60
    syscall

# pl_handle_clone(ptr, ref_offset): atomic increment.
.p2align 4
.global pl_handle_clone
pl_handle_clone:
    lock inc qword ptr [rdi+rsi]
    ret

# pl_handle_unref(ptr, ref_offset) -> 1 if the refcount reached 0.
.p2align 4
.global pl_handle_unref
pl_handle_unref:
    mov rax, -1
    lock xadd qword ptr [rdi+rsi], rax
    cmp rax, 1
    sete al
    movzx eax, al
    ret

# pl_shared_copy_str(Str*) -> Str* in the shared arena.
.p2align 4
.global pl_shared_copy_str
pl_shared_copy_str:
    sub rsp, 32
    mov [rsp], rdi
    mov rax, [rdi]
    mov [rsp+8], rax
    add rax, 8
    add rax, 15
    and rax, -16
    mov rdi, rax
    call .Larena_alloc
    mov rdi, rax
    mov rcx, [rsp+8]
    mov [rdi], rcx
    lea rdi, [rax+8]
    mov rsi, [rsp]
    lea rsi, [rsi+8]
    rep movsb
    add rsp, 32
    ret

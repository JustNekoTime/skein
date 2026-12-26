//! ELF linking for the native backend.
//!
//! Turns the object file Cranelift produced into a runnable static ELF: the
//! runtime stubs are mapped next to the generated code, symbols are resolved and
//! relocations are applied for x86-64 and ARM64. It needs nothing from the code
//! generator except the stub layout, so it lives apart from it.

use super::*;

struct LinkSection {
    index: SectionIndex,
    kind: SectionKind,
    align: u64,
    size: u64,
    file_offset: usize,
    address: u64,
    data: Vec<u8>,
    relocations: Vec<(u64, object::Relocation)>,
    undefined: bool,
}

pub(crate) fn link_object(
    object_bytes: &[u8],
    target: Target,
    debug_functions: &[DebugFunction],
) -> Result<Vec<u8>, CodegenError> {
    let file = object::File::parse(object_bytes)
        .map_err(|error| CodegenError::new(format!("object parse: {error}")))?;

    let mut sections = Vec::new();
    for section in file.sections() {
        let index = section.index();
        let kind = section.kind();
        let data = section.data().map_err(|error| {
            CodegenError::new(format!(
                "section {} data: {error}",
                section.name().unwrap_or("?")
            ))
        })?;
        let relocations: Vec<(u64, object::Relocation)> = section.relocations().collect();
        let size = section.size();
        let align = section.align().max(1);
        let include = matches!(
            kind,
            SectionKind::Text | SectionKind::Data | SectionKind::ReadOnlyData
        ) || (kind == SectionKind::UninitializedData && size > 0);
        sections.push(LinkSection {
            index,
            kind,
            align,
            size,
            file_offset: 0,
            address: 0,
            data: data.to_vec(),
            relocations,
            undefined: !include,
        });
    }

    let stubs = target.stubs();
    let mut output = vec![0u8; ELF_TEXT_OFFSET as usize];
    let start_address = ELF_BASE + ELF_TEXT_OFFSET;
    output.extend_from_slice(stubs.bytes);
    let print_address = start_address + stubs.print as u64;
    let print_int_address = start_address + stubs.print_int as u64;
    let panic_address = start_address + stubs.panic as u64;
    let exit_address = start_address + stubs.exit as u64;

    for section in sections
        .iter_mut()
        .filter(|section| section.kind == SectionKind::Text)
    {
        align_output(&mut output, section.align);
        section.file_offset = output.len();
        section.address = ELF_BASE + output.len() as u64;
        output.extend_from_slice(&section.data);
    }
    let text_end = output.len();

    let has_data_sections = sections.iter().any(|section| {
        matches!(section.kind, SectionKind::Data | SectionKind::ReadOnlyData)
            && !section.data.is_empty()
    });
    let has_bss = sections
        .iter()
        .any(|section| section.kind == SectionKind::UninitializedData && section.size > 0);
    let has_rw = has_data_sections || has_bss;
    let mut data_start = text_end;
    if has_rw {
        data_start = align_output(&mut output, 0x1000);
        for section in sections
            .iter_mut()
            .filter(|section| matches!(section.kind, SectionKind::Data | SectionKind::ReadOnlyData))
        {
            align_output(&mut output, section.align);
            section.file_offset = output.len();
            section.address = ELF_BASE + output.len() as u64;
            output.extend_from_slice(&section.data);
        }
    }

    let bss_start_file = output.len();
    let bss_start_addr = ELF_BASE + bss_start_file as u64;
    let mut bss_end = (output.len() as u64 + ELF_BASE).max(ELF_BASE + data_start as u64);
    for section in sections
        .iter_mut()
        .filter(|section| section.kind == SectionKind::UninitializedData && section.size > 0)
    {
        let aligned = align_output(&mut output, section.align);
        section.file_offset = aligned;
        section.address = ELF_BASE + aligned as u64;
        bss_end = section.address + section.size;
    }

    if bss_end > RUNTIME_BASE {
        return Err(CodegenError::new(
            "program data overlaps the runtime segment",
        ));
    }
    let program_data_end = output.len();
    let runtime_offset = align_output(&mut output, 0x1000);
    let heap_start = RUNTIME_BASE + RUNTIME_GLOBALS_SIZE;
    let mut runtime_globals = Vec::with_capacity(RUNTIME_GLOBALS_SIZE as usize);
    runtime_globals.extend_from_slice(&heap_start.to_le_bytes());
    runtime_globals.extend_from_slice(&(heap_start + HEAP_SIZE).to_le_bytes());
    runtime_globals.resize(RUNTIME_GLOBALS_SIZE as usize, 0);
    // Keep the runtime's heap lower bound in sync with the bump heap start.
    runtime_globals[0x80e0..0x80e8].copy_from_slice(&heap_start.to_le_bytes());
    // -1 means "no cached epoll registration yet".
    runtime_globals[RUNTIME_EPOLL_CACHED_FD..RUNTIME_EPOLL_CACHED_FD + 8]
        .copy_from_slice(&(-1i64).to_le_bytes());
    output.extend_from_slice(&runtime_globals);

    let mut symbol_addresses = HashMap::new();
    for symbol in file.symbols() {
        let Some(section_index) = symbol.section_index() else {
            continue;
        };
        let Some(section) = sections
            .iter()
            .find(|section| section.index == section_index)
        else {
            continue;
        };
        symbol_addresses.insert(symbol.index(), section.address + symbol.address());
    }

    let mut externals = HashMap::new();
    externals.insert("_start".to_string(), start_address);
    externals.insert("pl_print".to_string(), print_address);
    externals.insert("pl_println_int".to_string(), print_int_address);
    externals.insert("pl_panic".to_string(), panic_address);
    externals.insert("pl_exit".to_string(), exit_address);
    externals.insert(
        "pl_trace_enter".to_string(),
        start_address + stubs.trace_enter as u64,
    );
    externals.insert(
        "pl_trace_leave".to_string(),
        start_address + stubs.trace_leave as u64,
    );
    for (name, offset) in [
        ("pl_println_str", stubs.println_str),
        ("pl_str_concat", stubs.str_concat),
        ("pl_str_eq", stubs.str_eq),
        ("pl_str_len", stubs.str_len),
        ("pl_alloc", stubs.alloc),
        ("pl_free", Some(stubs.free)),
        ("pl_list_get", stubs.list_get),
        ("pl_list_concat", stubs.list_concat),
        ("pl_list_slice", Some(stubs.list_slice)),
        ("pl_list_get_safe", Some(stubs.list_get_safe)),
        ("pl_println_char", Some(stubs.print_char)),
        ("pl_int_to_str", Some(stubs.int_to_str)),
        ("pl_int_fmt", Some(stubs.int_fmt)),
        ("pl_bool_to_str", Some(stubs.bool_to_str)),
        ("pl_char_to_str", Some(stubs.char_to_str)),
        ("pl_println_float", Some(stubs.print_float)),
        ("pl_float_to_str", Some(stubs.float_to_str)),
        ("pl_bytes_get", Some(stubs.bytes_get)),
        ("pl_bytes_slice", Some(stubs.bytes_slice)),
        ("pl_bytes_patch", Some(stubs.bytes_patch)),
        ("pl_bytes_to_str", Some(stubs.bytes_to_str)),
        ("pl_bytes_display", Some(stubs.bytes_display)),
        ("pl_println_bytes", Some(stubs.println_bytes)),
        ("pl_read_file", Some(stubs.read_file)),
        ("pl_read_stdin", Some(stubs.read_stdin)),
        ("pl_write_file", Some(stubs.write_file)),
        ("pl_append_file", Some(stubs.append_file)),
        ("pl_file_exists", Some(stubs.file_exists)),
        ("pl_env_get", Some(stubs.env_get)),
        ("pl_raise", Some(stubs.raise)),
        ("pl_sleep", Some(stubs.sleep)),
        ("pl_str_starts", Some(stubs.str_starts)),
        ("pl_str_ends", Some(stubs.str_ends)),
        ("pl_str_trim", Some(stubs.str_trim)),
        ("pl_parse_int", Some(stubs.parse_int)),
        ("pl_parse_float", Some(stubs.parse_float)),
        ("pl_fmt_fixed", Some(stubs.fmt_fixed)),
        ("pl_read_u32", Some(stubs.read_u32)),
        ("pl_read_u64", Some(stubs.read_u64)),
        ("pl_write_u32", Some(stubs.write_u32)),
        ("pl_write_u64", Some(stubs.write_u64)),
        ("pl_elf_is_valid", Some(stubs.elf_is_valid)),
        ("pl_elf_section", Some(stubs.elf_section)),
        ("pl_str_slice", Some(stubs.str_slice)),
        ("pl_str_replace", Some(stubs.str_replace)),
        ("pl_str_split", Some(stubs.str_split)),
        ("pl_str_split_whitespace", Some(stubs.str_split_whitespace)),
        ("pl_spawn_begin", Some(stubs.spawn_begin)),
        ("pl_task_return", Some(stubs.task_return)),
        ("pl_task_await", Some(stubs.task_await)),
        ("pl_task_self", Some(stubs.task_self)),
        ("pl_task_cancel", Some(stubs.task_cancel)),
        ("pl_task_release", Some(stubs.task_release)),
        ("pl_list_reverse", Some(stubs.list_reverse)),
        ("pl_list_take", Some(stubs.list_take)),
        ("pl_list_drop", Some(stubs.list_drop)),
        ("pl_list_push", Some(stubs.list_push)),
        ("pl_list_range", Some(stubs.list_range)),
        ("pl_list_sum_int", Some(stubs.list_sum_int)),
        ("pl_list_sum_float", Some(stubs.list_sum_float)),
        ("pl_str_cmp", Some(stubs.str_cmp)),
        ("pl_str_chars", Some(stubs.str_chars)),
        ("pl_str_join", Some(stubs.str_join)),
        ("pl_str_find", Some(stubs.str_find)),
        ("pl_tcp_listen", Some(stubs.tcp_listen)),
        ("pl_tcp_accept", Some(stubs.tcp_accept)),
        ("pl_tcp_read", Some(stubs.tcp_read)),
        ("pl_tcp_read_line", Some(stubs.tcp_read_line)),
        ("pl_tcp_write", Some(stubs.tcp_write)),
        ("pl_tcp_local_addr", Some(stubs.tcp_local_addr)),
        ("pl_tcp_close", Some(stubs.tcp_close)),
        ("pl_tcp_nonblocking", Some(stubs.tcp_nonblocking)),
        ("pl_tcp_accept_opt", Some(stubs.tcp_accept_opt)),
        ("pl_tcp_read_opt", Some(stubs.tcp_read_opt)),
        ("pl_shared_new", Some(stubs.shared_new)),
        ("pl_shared_get", Some(stubs.shared_get)),
        ("pl_mutex_new", Some(stubs.mutex_new)),
        ("pl_mutex_get", Some(stubs.mutex_get)),
        ("pl_mutex_set", Some(stubs.mutex_set)),
        ("pl_mutex_lock", Some(stubs.mutex_lock)),
        ("pl_mutex_unlock", Some(stubs.mutex_unlock)),
        ("pl_chan_new", Some(stubs.chan_new)),
        ("pl_chan_send", Some(stubs.chan_send)),
        ("pl_chan_recv", Some(stubs.chan_recv)),
        ("pl_handle_clone", Some(stubs.handle_clone)),
        ("pl_handle_unref", Some(stubs.handle_unref)),
        ("pl_shared_copy_str", Some(stubs.shared_copy_str)),
        ("pl_arena_alloc", Some(stubs.arena_alloc)),
        ("pl_arena_clone_str", Some(stubs.arena_clone_str)),
        ("pl_arena_free", Some(stubs.arena_free)),
        ("pl_heap_clone_str", Some(stubs.heap_clone_str)),
        ("pl_args_list", stubs.args_list),
    ] {
        if let Some(offset) = offset {
            externals.insert(name.to_string(), start_address + offset as u64);
        }
    }
    let entry_address = file
        .symbols()
        .find(|symbol| symbol.name().ok() == Some("__pl_entry"))
        .map(|symbol| {
            let section_index = symbol
                .section_index()
                .ok_or_else(|| CodegenError::new("__pl_entry has no section"))?;
            let section = sections
                .iter()
                .find(|section| section.index == section_index)
                .ok_or_else(|| CodegenError::new("__pl_entry section not found"))?;
            Ok::<u64, CodegenError>(section.address + symbol.address())
        })
        .transpose()?
        .ok_or_else(|| CodegenError::new("object has no `__pl_entry` symbol"))?;

    match target {
        Target::X86_64 => {
            // rel32 field of the __pl_entry call in _start.
            let call_offset = ELF_TEXT_OFFSET as usize + X86_ENTRY_CALL_OFFSET;
            let next_ip = start_address as i64 + X86_ENTRY_CALL_OFFSET as i64 + 4;
            let displacement = entry_address as i64 - next_ip;
            let displacement = i32::try_from(displacement)
                .map_err(|_| CodegenError::new("__pl_entry is too far from _start"))?;
            output[call_offset..call_offset + 4].copy_from_slice(&displacement.to_le_bytes());
        }
        Target::Aarch64 => {
            // bl __pl_entry instruction in _start; pc = instruction address.
            let call_offset = ELF_TEXT_OFFSET as usize + AARCH64_ENTRY_CALL_OFFSET;
            let delta = (entry_address as i64
                - (start_address as i64 + AARCH64_ENTRY_CALL_OFFSET as i64))
                >> 2;
            if !(-(1i64 << 25)..(1i64 << 25)).contains(&delta) {
                return Err(CodegenError::new("__pl_entry is too far from _start"));
            }
            let mut word = u32::from_le_bytes(
                output[call_offset..call_offset + 4]
                    .try_into()
                    .expect("instruction"),
            );
            word = (word & !0x03ff_ffff) | (delta as u32 & 0x03ff_ffff);
            output[call_offset..call_offset + 4].copy_from_slice(&word.to_le_bytes());
        }
    }

    let mut symbol_names = HashMap::new();
    for symbol in file.symbols() {
        if let Ok(name) = symbol.name() {
            symbol_names.insert(symbol.index(), name.to_string());
        }
    }

    let mut debug_addresses = HashMap::new();
    for symbol in file.symbols() {
        let Ok(name) = symbol.name() else {
            continue;
        };
        let Some(address) = symbol_addresses.get(&symbol.index()).copied() else {
            continue;
        };
        debug_addresses.insert(name.to_string(), (address, symbol.size()));
    }
    let debug = dwarf::build(debug_functions, &debug_addresses).map_err(CodegenError::new)?;

    let mut section_addresses = HashMap::new();
    for section in &sections {
        section_addresses.insert(section.index, section.address);
    }

    for section in &sections {
        if section.undefined {
            continue;
        }
        let mut data = section.data.clone();
        for (offset, relocation) in &section.relocations {
            let symbol_value = match relocation.target() {
                RelocationTarget::Symbol(index) => {
                    resolve_symbol(index, &symbol_addresses, &symbol_names, &externals)?
                }
                RelocationTarget::Section(index) => *section_addresses
                    .get(&index)
                    .ok_or_else(|| CodegenError::new("relocation section not found"))?,
                RelocationTarget::Absolute => 0,
                _ => {
                    return Err(CodegenError::new("unknown relocation target"));
                }
            };
            let place = section.address + offset;
            apply_relocation(
                &mut data,
                *offset as usize,
                relocation,
                target,
                symbol_value,
                place,
            )?;
        }
        let start = section.file_offset;
        output[start..start + data.len()].copy_from_slice(&data);
    }

    let mut segments = vec![ProgramSegment {
        offset: 0,
        vaddr: ELF_BASE,
        file_size: text_end as u64,
        mem_size: text_end as u64,
        flags: 5, // R | X
    }];
    if has_rw {
        let rw_file_size = (program_data_end as u64).saturating_sub(data_start as u64);
        let rw_mem_size = bss_end
            .saturating_sub(ELF_BASE + data_start as u64)
            .max(rw_file_size);
        segments.push(ProgramSegment {
            offset: data_start as u64,
            vaddr: ELF_BASE + data_start as u64,
            file_size: rw_file_size,
            mem_size: rw_mem_size,
            flags: 6, // R | W
        });
    }
    segments.push(ProgramSegment {
        offset: runtime_offset as u64,
        vaddr: RUNTIME_BASE,
        file_size: RUNTIME_GLOBALS_SIZE,
        mem_size: RUNTIME_GLOBALS_SIZE + HEAP_SIZE,
        flags: 6, // R | W
    });

    let mut symtab = vec![0u8; 24];
    let mut strtab = vec![0u8];
    for symbol in file.symbols() {
        let Ok(name) = symbol.name() else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let Some(section_index) = symbol.section_index() else {
            continue;
        };
        let Some(section) = sections
            .iter()
            .find(|section| section.index == section_index)
        else {
            continue;
        };
        let (shndx, info) = match section.kind {
            SectionKind::Text => (1u16, 0x12u8), // GLOBAL | FUNC
            SectionKind::Data | SectionKind::ReadOnlyData => (2u16, 0x11u8), // OBJECT
            SectionKind::UninitializedData => (3u16, 0x11u8),
            _ => continue,
        };
        let name_offset = strtab.len() as u32;
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
        symtab.extend_from_slice(&name_offset.to_le_bytes());
        symtab.push(info);
        symtab.push(0);
        symtab.extend_from_slice(&shndx.to_le_bytes());
        symtab.extend_from_slice(&(section.address + symbol.address()).to_le_bytes());
        symtab.extend_from_slice(&symbol.size().to_le_bytes());
    }

    let symtab_offset = align_output(&mut output, 8);
    output.extend_from_slice(&symtab);
    let strtab_offset = output.len();
    output.extend_from_slice(&strtab);

    let debug_info_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.info);
    let debug_abbrev_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.abbrev);
    let debug_line_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.line);
    let debug_line_str_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.line_str);
    let debug_str_offset = align_output(&mut output, 1);
    output.extend_from_slice(&debug.str);

    let mut shstrtab = vec![0u8];
    let text_name = add_section_name(&mut shstrtab, ".text");
    let data_name = add_section_name(&mut shstrtab, ".data");
    let bss_name = add_section_name(&mut shstrtab, ".bss");
    let runtime_name = add_section_name(&mut shstrtab, ".runtime");
    let heap_name = add_section_name(&mut shstrtab, ".heap");
    let symtab_name = add_section_name(&mut shstrtab, ".symtab");
    let strtab_name = add_section_name(&mut shstrtab, ".strtab");
    let debug_info_name = add_section_name(&mut shstrtab, ".debug_info");
    let debug_abbrev_name = add_section_name(&mut shstrtab, ".debug_abbrev");
    let debug_line_name = add_section_name(&mut shstrtab, ".debug_line");
    let debug_line_str_name = add_section_name(&mut shstrtab, ".debug_line_str");
    let debug_str_name = add_section_name(&mut shstrtab, ".debug_str");
    let shstrtab_name = add_section_name(&mut shstrtab, ".shstrtab");
    let shstrtab_offset = output.len();
    output.extend_from_slice(&shstrtab);
    let shoff = align_output(&mut output, 8);

    let bss_size = bss_end.saturating_sub(bss_start_addr);
    // The order is fixed: 0 null, 1 .text, 2 .data, 3 .bss,
    // 4 .runtime, 5 .heap, 6 .symtab, 7 .strtab,
    // 8 .debug_info, 9 .debug_abbrev, 10 .debug_line,
    // 11 .debug_line_str, 12 .debug_str, 13 .shstrtab.
    let strtab_section_index = 7u32;
    let shstrtab_section_index = 13u16;
    let headers = [
        SectionHeader {
            name: 0,
            sh_type: 0,
            flags: 0,
            addr: 0,
            offset: 0,
            size: 0,
            link: 0,
            info: 0,
            align: 0,
            entsize: 0,
        },
        SectionHeader {
            name: text_name,
            sh_type: 1,
            flags: 0x6,
            addr: ELF_BASE + ELF_TEXT_OFFSET,
            offset: ELF_TEXT_OFFSET,
            size: (text_end as u64).saturating_sub(ELF_TEXT_OFFSET),
            link: 0,
            info: 0,
            align: 16,
            entsize: 0,
        },
        SectionHeader {
            name: data_name,
            sh_type: 1,
            flags: 0x3,
            addr: ELF_BASE + data_start as u64,
            offset: data_start as u64,
            size: (program_data_end as u64).saturating_sub(data_start as u64),
            link: 0,
            info: 0,
            align: 8,
            entsize: 0,
        },
        SectionHeader {
            name: bss_name,
            sh_type: 8,
            flags: 0x3,
            addr: bss_start_addr,
            offset: bss_start_file as u64,
            size: bss_size,
            link: 0,
            info: 0,
            align: 8,
            entsize: 0,
        },
        SectionHeader {
            name: runtime_name,
            sh_type: 1,
            flags: 0x3,
            addr: RUNTIME_BASE,
            offset: runtime_offset as u64,
            size: RUNTIME_GLOBALS_SIZE,
            link: 0,
            info: 0,
            align: 8,
            entsize: 0,
        },
        SectionHeader {
            name: heap_name,
            sh_type: 8,
            flags: 0x3,
            addr: RUNTIME_BASE + RUNTIME_GLOBALS_SIZE,
            offset: runtime_offset as u64 + RUNTIME_GLOBALS_SIZE,
            size: HEAP_SIZE,
            link: 0,
            info: 0,
            align: 16,
            entsize: 0,
        },
        SectionHeader {
            name: symtab_name,
            sh_type: 2,
            flags: 0,
            addr: 0,
            offset: symtab_offset as u64,
            size: symtab.len() as u64,
            link: strtab_section_index,
            info: 1,
            align: 8,
            entsize: 24,
        },
        SectionHeader {
            name: strtab_name,
            sh_type: 3,
            flags: 0,
            addr: 0,
            offset: strtab_offset as u64,
            size: strtab.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_info_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_info_offset as u64,
            size: debug.info.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_abbrev_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_abbrev_offset as u64,
            size: debug.abbrev.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_line_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_line_offset as u64,
            size: debug.line.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_line_str_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_line_str_offset as u64,
            size: debug.line_str.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: debug_str_name,
            sh_type: 1,
            flags: 0,
            addr: 0,
            offset: debug_str_offset as u64,
            size: debug.str.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
        SectionHeader {
            name: shstrtab_name,
            sh_type: 3,
            flags: 0,
            addr: 0,
            offset: shstrtab_offset as u64,
            size: shstrtab.len() as u64,
            link: 0,
            info: 0,
            align: 1,
            entsize: 0,
        },
    ];
    output.resize(shoff + headers.len() * 64, 0);
    write_section_headers(&mut output, shoff, &headers);
    write_elf_header(
        &mut output,
        start_address,
        &segments,
        shoff as u64,
        headers.len() as u16,
        shstrtab_section_index,
        target.machine(),
    );
    Ok(output)
}

#[derive(Clone, Copy, Debug)]
struct SectionHeader {
    name: u32,
    sh_type: u32,
    flags: u64,
    addr: u64,
    offset: u64,
    size: u64,
    link: u32,
    info: u32,
    align: u64,
    entsize: u64,
}

fn add_section_name(table: &mut Vec<u8>, name: &str) -> u32 {
    let offset = table.len() as u32;
    table.extend_from_slice(name.as_bytes());
    table.push(0);
    offset
}

fn write_section_headers(output: &mut [u8], shoff: usize, headers: &[SectionHeader]) {
    for (index, header) in headers.iter().enumerate() {
        let base = shoff + index * 64;
        output[base..base + 4].copy_from_slice(&header.name.to_le_bytes());
        output[base + 4..base + 8].copy_from_slice(&header.sh_type.to_le_bytes());
        output[base + 8..base + 16].copy_from_slice(&header.flags.to_le_bytes());
        output[base + 16..base + 24].copy_from_slice(&header.addr.to_le_bytes());
        output[base + 24..base + 32].copy_from_slice(&header.offset.to_le_bytes());
        output[base + 32..base + 40].copy_from_slice(&header.size.to_le_bytes());
        output[base + 40..base + 44].copy_from_slice(&header.link.to_le_bytes());
        output[base + 44..base + 48].copy_from_slice(&header.info.to_le_bytes());
        output[base + 48..base + 56].copy_from_slice(&header.align.to_le_bytes());
        output[base + 56..base + 64].copy_from_slice(&header.entsize.to_le_bytes());
    }
}

#[derive(Clone, Copy, Debug)]
struct ProgramSegment {
    offset: u64,
    vaddr: u64,
    file_size: u64,
    mem_size: u64,
    flags: u32,
}

fn resolve_symbol(
    index: SymbolIndex,
    symbols: &HashMap<SymbolIndex, u64>,
    names: &HashMap<SymbolIndex, String>,
    externals: &HashMap<String, u64>,
) -> Result<u64, CodegenError> {
    if let Some(address) = symbols.get(&index) {
        return Ok(*address);
    }
    if let Some(name) = names.get(&index) {
        if let Some(address) = externals.get(name) {
            return Ok(*address);
        }
        return Err(CodegenError::new(format!(
            "failed to resolve external symbol `{name}`"
        )));
    }
    Err(CodegenError::new("relocation to an unknown symbol"))
}

fn apply_relocation(
    data: &mut [u8],
    offset: usize,
    relocation: &object::Relocation,
    target: Target,
    symbol: u64,
    place: u64,
) -> Result<(), CodegenError> {
    let implicit = if relocation.has_implicit_addend() {
        read_implicit_addend(data, offset, relocation.size())?
    } else {
        0
    };
    let addend = relocation.addend() + implicit;
    if target == Target::Aarch64 {
        return apply_relocation_aarch64(data, offset, relocation, symbol, place, addend);
    }
    let value = match relocation.kind() {
        RelocationKind::Relative | RelocationKind::PltRelative => {
            (symbol as i64).wrapping_add(addend) - place as i64
        }
        RelocationKind::Absolute => (symbol as i64).wrapping_add(addend),
        other => {
            return Err(CodegenError::new(format!(
                "unsupported relocation {other:?}"
            )));
        }
    };
    match relocation.size() {
        32 => {
            let value = i32::try_from(value)
                .map_err(|_| CodegenError::new("32-bit relocation does not fit in range"))?;
            if offset + 4 > data.len() {
                return Err(CodegenError::new("relocation past the end of the section"));
            }
            data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        64 => {
            if offset + 8 > data.len() {
                return Err(CodegenError::new("relocation past the end of the section"));
            }
            data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        size => {
            return Err(CodegenError::new(format!(
                "unsupported relocation size {size}"
            )));
        }
    }
    Ok(())
}

fn apply_relocation_aarch64(
    data: &mut [u8],
    offset: usize,
    relocation: &object::Relocation,
    symbol: u64,
    place: u64,
    addend: i64,
) -> Result<(), CodegenError> {
    let r_type = match relocation.flags() {
        object::RelocationFlags::Elf { r_type } => r_type,
        other => {
            return Err(CodegenError::new(format!(
                "AArch64: unsupported flags {other:?}"
            )));
        }
    };
    let value = symbol as i64 + addend;
    match r_type {
        // R_AARCH64_ABS64
        257 => write_u64(data, offset, value)?,
        // R_AARCH64_CALL26 / R_AARCH64_JUMP26
        282 | 283 => {
            let delta = (value - place as i64) >> 2;
            if !(-(1i64 << 25)..(1i64 << 25)).contains(&delta) {
                return Err(CodegenError::new("AArch64 branch out of range"));
            }
            let mut word = read_u32(data, offset)?;
            word = (word & !0x03ff_ffff) | (delta as u32 & 0x03ff_ffff);
            write_u32(data, offset, word)?;
        }
        // R_AARCH64_ADR_PREL_PG_HI21
        275 => {
            let target_page = value & !0xfff;
            let place_page = (place & !0xfff) as i64;
            let delta = (target_page - place_page) >> 12;
            if !(-(1i64 << 20)..(1i64 << 20)).contains(&delta) {
                return Err(CodegenError::new("AArch64 ADRP out of range"));
            }
            let delta = delta as u32;
            let mut word = read_u32(data, offset)?;
            word &= !((0x3u32 << 29) | (0x7ffffu32 << 5));
            word |= (delta & 0x3) << 29;
            word |= ((delta >> 2) & 0x7ffff) << 5;
            write_u32(data, offset, word)?;
        }
        // R_AARCH64_ADD_ABS_LO12_NC
        277 => {
            let mut word = read_u32(data, offset)?;
            word &= !(0xfffu32 << 10);
            word |= ((value as u64 & 0xfff) as u32) << 10;
            write_u32(data, offset, word)?;
        }
        // R_AARCH64_LDST64_ABS_LO12_NC
        285 => {
            let mut word = read_u32(data, offset)?;
            word &= !(0xfffu32 << 10);
            word |= (((value as u64 & 0xfff) >> 3) as u32) << 10;
            write_u32(data, offset, word)?;
        }
        // R_AARCH64_LDST128_ABS_LO12_NC
        286 => {
            let mut word = read_u32(data, offset)?;
            word &= !(0xfffu32 << 10);
            word |= (((value as u64 & 0xfff) >> 4) as u32) << 10;
            write_u32(data, offset, word)?;
        }
        other => {
            return Err(CodegenError::new(format!(
                "AArch64: unsupported relocation R_AARCH64_{other}"
            )));
        }
    }
    Ok(())
}

fn read_u32(data: &[u8], offset: usize) -> Result<u32, CodegenError> {
    let bytes: [u8; 4] = data
        .get(offset..offset + 4)
        .ok_or_else(|| CodegenError::new("relocation past the end of the section"))?
        .try_into()
        .expect("slice length");
    Ok(u32::from_le_bytes(bytes))
}

fn write_u32(data: &mut [u8], offset: usize, value: u32) -> Result<(), CodegenError> {
    if offset + 4 > data.len() {
        return Err(CodegenError::new("relocation past the end of the section"));
    }
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn write_u64(data: &mut [u8], offset: usize, value: i64) -> Result<(), CodegenError> {
    if offset + 8 > data.len() {
        return Err(CodegenError::new("relocation past the end of the section"));
    }
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn read_implicit_addend(data: &[u8], offset: usize, size: u8) -> Result<i64, CodegenError> {
    match size {
        32 => {
            let bytes: [u8; 4] = data
                .get(offset..offset + 4)
                .ok_or_else(|| CodegenError::new("addend past the end of the section"))?
                .try_into()
                .expect("slice length");
            Ok(i64::from(i32::from_le_bytes(bytes)))
        }
        64 => {
            let bytes: [u8; 8] = data
                .get(offset..offset + 8)
                .ok_or_else(|| CodegenError::new("addend past the end of the section"))?
                .try_into()
                .expect("slice length");
            Ok(i64::from_le_bytes(bytes))
        }
        _ => Err(CodegenError::new("unknown addend size")),
    }
}

fn align_output(output: &mut Vec<u8>, align: u64) -> usize {
    let align = align.max(1) as usize;
    let remainder = output.len() % align;
    if remainder != 0 {
        output.resize(output.len() + (align - remainder), 0);
    }
    output.len()
}

fn write_elf_header(
    output: &mut [u8],
    entry: u64,
    segments: &[ProgramSegment],
    shoff: u64,
    shnum: u16,
    shstrndx: u16,
    machine: u16,
) {
    output[0..4].copy_from_slice(b"\x7fELF");
    output[4] = 2; // ELFCLASS64
    output[5] = 1; // ELFDATA2LSB
    output[6] = 1; // EV_CURRENT
    output[7] = 0; // System V ABI
    // e_type = ET_EXEC
    output[16..18].copy_from_slice(&2u16.to_le_bytes());
    // e_machine
    output[18..20].copy_from_slice(&machine.to_le_bytes());
    // e_version
    output[20..24].copy_from_slice(&1u32.to_le_bytes());
    // e_entry
    output[24..32].copy_from_slice(&entry.to_le_bytes());
    // e_phoff
    output[32..40].copy_from_slice(&64u64.to_le_bytes());
    // e_shoff
    output[40..48].copy_from_slice(&shoff.to_le_bytes());
    // e_flags = 0
    // e_ehsize
    output[52..54].copy_from_slice(&64u16.to_le_bytes());
    // e_phentsize
    output[54..56].copy_from_slice(&56u16.to_le_bytes());
    // e_phnum
    output[56..58].copy_from_slice(&(segments.len() as u16).to_le_bytes());
    // e_shentsize
    output[58..60].copy_from_slice(&64u16.to_le_bytes());
    // e_shnum
    output[60..62].copy_from_slice(&shnum.to_le_bytes());
    // e_shstrndx
    output[62..64].copy_from_slice(&shstrndx.to_le_bytes());

    for (index, segment) in segments.iter().enumerate() {
        let ph = 64 + index * 56;
        // p_type = PT_LOAD
        output[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes());
        // p_flags
        output[ph + 4..ph + 8].copy_from_slice(&segment.flags.to_le_bytes());
        // p_offset
        output[ph + 8..ph + 16].copy_from_slice(&segment.offset.to_le_bytes());
        // p_vaddr
        output[ph + 16..ph + 24].copy_from_slice(&segment.vaddr.to_le_bytes());
        // p_paddr
        output[ph + 24..ph + 32].copy_from_slice(&segment.vaddr.to_le_bytes());
        // p_filesz
        output[ph + 32..ph + 40].copy_from_slice(&segment.file_size.to_le_bytes());
        // p_memsz
        output[ph + 40..ph + 48].copy_from_slice(&segment.mem_size.to_le_bytes());
        // p_align
        output[ph + 48..ph + 56].copy_from_slice(&0x1000u64.to_le_bytes());
    }
}

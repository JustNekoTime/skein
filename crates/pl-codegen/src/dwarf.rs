//! Minimal DWARF information for native binaries.
//!
//! Currently generates `.debug_info`, `.debug_abbrev`, `.debug_line`,
//! `.debug_line_str` and `.debug_str` with one CU and an entry for each
//! Skein function. Lines inside a function are not mapped: the line/column
//! correspond to the function declaration.

use std::collections::HashMap;

use gimli::write::{
    Address, AttributeValue, Dwarf, EndianVec, LineProgram, LineString, Sections, Unit,
};
use gimli::{Encoding, Format, LineEncoding, LittleEndian, constants};

use crate::DebugFunction;

#[derive(Debug, Default)]
pub struct DwarfSections {
    pub info: Vec<u8>,
    pub abbrev: Vec<u8>,
    pub line: Vec<u8>,
    pub line_str: Vec<u8>,
    pub str: Vec<u8>,
}

pub fn build(
    functions: &[DebugFunction],
    addresses: &HashMap<String, (u64, u64)>,
) -> Result<DwarfSections, String> {
    let mut entries: Vec<(&DebugFunction, u64, u64)> = functions
        .iter()
        .filter_map(|function| {
            let (address, size) = *addresses.get(&function.name)?;
            Some((function, address, size))
        })
        .collect();
    if entries.is_empty() {
        return Ok(DwarfSections::default());
    }
    entries.sort_by_key(|(_, address, _)| *address);

    let first_file = entries[0].0.file.clone();
    let low_pc = entries[0].1;
    let high_pc = entries
        .iter()
        .map(|(_, address, size)| address + (*size).max(1))
        .max()
        .unwrap_or(low_pc + 1);

    let encoding = Encoding {
        format: Format::Dwarf32,
        version: 4,
        address_size: 8,
    };
    let mut line_program = LineProgram::new(
        encoding,
        LineEncoding::default(),
        LineString::String(b".".to_vec()),
        LineString::String(first_file.as_bytes().to_vec()),
        None,
    );
    let file_id = line_program.add_file(
        LineString::String(first_file.as_bytes().to_vec()),
        line_program.default_directory(),
        None,
    );
    line_program.begin_sequence(Some(Address::Constant(low_pc)));
    for (function, address, _) in &entries {
        let row = line_program.row();
        row.address_offset = address - low_pc;
        row.file = file_id;
        row.line = function.line.max(1);
        row.column = function.column.max(1);
        line_program.generate_row();
    }
    line_program.end_sequence(high_pc - low_pc);

    let mut unit = Unit::new(encoding, line_program);
    {
        let root = unit.get_mut(unit.root());
        root.set(
            constants::DW_AT_name,
            AttributeValue::String(first_file.as_bytes().to_vec()),
        );
        root.set(
            constants::DW_AT_comp_dir,
            AttributeValue::String(b".".to_vec()),
        );
        root.set(
            constants::DW_AT_low_pc,
            AttributeValue::Address(Address::Constant(low_pc)),
        );
        root.set(
            constants::DW_AT_high_pc,
            AttributeValue::Udata(high_pc.saturating_sub(low_pc)),
        );
        root.set(constants::DW_AT_stmt_list, AttributeValue::LineProgramRef);

        for (function, address, size) in &entries {
            let child = unit.add(unit.root(), constants::DW_TAG_subprogram);
            let entry = unit.get_mut(child);
            entry.set(
                constants::DW_AT_name,
                AttributeValue::String(function.name.as_bytes().to_vec()),
            );
            entry.set(
                constants::DW_AT_low_pc,
                AttributeValue::Address(Address::Constant(*address)),
            );
            entry.set(
                constants::DW_AT_high_pc,
                AttributeValue::Udata((*size).max(1)),
            );
            entry.set(
                constants::DW_AT_decl_file,
                AttributeValue::FileIndex(Some(file_id)),
            );
            entry.set(
                constants::DW_AT_decl_line,
                AttributeValue::Udata(function.line.max(1)),
            );
            entry.set(
                constants::DW_AT_decl_column,
                AttributeValue::Udata(function.column.max(1)),
            );
        }
    }

    let mut dwarf = Dwarf::new();
    dwarf.units.add(unit);
    let mut sections = Sections::new(EndianVec::new(LittleEndian));
    dwarf
        .write(&mut sections)
        .map_err(|error| format!("dwarf write: {error}"))?;

    Ok(DwarfSections {
        info: sections.debug_info.0.take(),
        abbrev: sections.debug_abbrev.0.take(),
        line: sections.debug_line.0.take(),
        line_str: sections.debug_line_str.0.take(),
        str: sections.debug_str.0.take(),
    })
}

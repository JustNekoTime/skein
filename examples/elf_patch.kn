# M7: безопасный патч секции ELF.
# По умолчанию патчит копию текущего процесса в /tmp; исходный файл не меняется.
fn patch_section(
  data: &Bytes,
  output: Str,
  section: &Str,
  offset: Int,
  replacement: Bytes,
) -> Bool {
  if not elf_is_valid(data) {
    return false
  }
  if offset < 0 {
    return false
  }
  let section_size = elf_section_size(data, section)
  let replacement_len = bytes_len(&replacement)
  if offset + replacement_len > section_size {
    return false
  }
  let section_offset = elf_section_offset(data, section)
  let patched = bytes_patch(data, section_offset + offset, replacement)
  write_file_bytes(output, patched)
  true
}

fn main(args: [Str]) {
  let input = match args {
    [path, ..] => path
    [] => "/proc/self/exe"
  }
  let data = read_file_bytes(input)
  assert(elf_is_valid(&data))

  let section = if elf_section_exists(&data, &".comment") {
    ".comment"
  } else {
    ".text"
  }
  assert(patch_section(&data, "/tmp/pl_elf_patch_demo.elf", &section, 0, b"PL"))

  let check = read_file_bytes("/tmp/pl_elf_patch_demo.elf")
  let section_offset = elf_section_offset(&check, &section)
  assert(eq(bytes_slice(&check, section_offset, section_offset + 2), b"PL"))
  println("patched " + section + " at " + fmt_hex(section_offset) + " -> /tmp/pl_elf_patch_demo.elf")
}

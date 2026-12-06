# Hexdump на PL: offset, 16 байт в hex, ASCII-колонка.
# С аргументом дампит файл, без аргументов читает stdin (read_stdin_bytes).

fn hex_byte(value: Int) -> Str {
  "{value:02x}"
}

fn ascii_char(value: Int) -> Str {
  if value >= 32 and value <= 126 {
    let printable = chars(&" !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{{|}}~")
    str(printable[value - 32])
  } else {
    "."
  }
}

fn hexdump(data: &Bytes) {
  let len = bytes_len(data)
  let mut offset = 0
  while offset < len {
    let mut line = "{offset:08x}" + "  "
    let mut i = 0
    while i < 16 {
      if offset + i < len {
        line := clone(line) + hex_byte(bytes_get(data, offset + i)) + " "
      } else {
        line := clone(line) + "   "
      }
      if i == 7 {
        line := clone(line) + " "
      }
      i := i + 1
    }
    line := clone(line) + " |"
    let mut j = 0
    while j < 16 {
      if offset + j < len {
        line := clone(line) + ascii_char(bytes_get(data, offset + j))
      } else {
        line := clone(line) + " "
      }
      j := j + 1
    }
    line := clone(line) + "|"
    println(line)
    offset := offset + 16
  }
}

fn main(args: [Str]) {
  let data = match args {
    [path, ..] => read_file_bytes(path)
    [] => read_stdin_bytes()
  }
  hexdump(&data)
}

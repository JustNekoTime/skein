# Hexdump на PL: offset, 16 байт в hex, ASCII-колонка.
# Без аргументов создаёт демо-файл и печатает его дамп.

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
  let demo = len(args) == 0
  let path = match args {
    [given, ..] => given
    [] => "/tmp/pl_hexdump_demo.bin"
  }
  if demo {
    write_file_bytes(clone(path), b"Hello, hexdump!\nmore")
  }
  let data = read_file_bytes(path)
  hexdump(&data)
}

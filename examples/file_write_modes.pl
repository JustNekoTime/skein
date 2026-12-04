# Запись в текущую позицию, append и truncate.
fn main() {
  let file = create("/tmp/pl_m3_write_modes.txt")
  write(&mut file, "abc")
  seek(&mut file, 1)
  write(&mut file, "X")
  append(&mut file, "!")
  close(file)

  let readback = open("/tmp/pl_m3_write_modes.txt")
  println(read(&readback))
  close(readback)

  let file = open("/tmp/pl_m3_write_modes.txt")
  truncate(&mut file)
  close(file)

  let empty = open("/tmp/pl_m3_write_modes.txt")
  println(len(read(&empty)))
  close(empty)
}

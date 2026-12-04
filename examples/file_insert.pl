# Запись в текущую позицию после seek.
fn main() {
  let file = create("/tmp/pl_m3g_insert_example.txt")
  write(&mut file, "abc")
  seek(&mut file, 1)
  write(&mut file, "X")
  close(file)

  let readback = open("/tmp/pl_m3g_insert_example.txt")
  println(read(&readback))
  close(readback)
}

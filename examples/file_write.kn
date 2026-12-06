# Linear File API: create/write/close и чтение обратно.
fn main() {
  let file = create("/tmp/pl_m3e_write.txt")
  write(&mut file, "hello")
  write(&mut file, " world")
  close(file)

  let readback = open("/tmp/pl_m3e_write.txt")
  let data = read(&readback)
  println(data)
  close(readback)
}

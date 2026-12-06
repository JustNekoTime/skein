# Streaming-чтение: read_line, seek, read_bytes.
fn main() {
  let file = create("/tmp/pl_m3f_stream.txt")
  write(&mut file, "one\ntwo\nthree")
  close(file)

  let stream = open("/tmp/pl_m3f_stream.txt")
  println(read_line(&mut stream))
  println(read_line(&mut stream))
  seek(&mut stream, 0)
  println(read_bytes(&mut stream, 3))
  close(stream)
}

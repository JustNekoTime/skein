# Linear File API: открыть, прочитать, закрыть.
fn main() {
  let file = open("examples/hello.pl")
  let data = read(&file)
  println(len(data))
  close(file)
}

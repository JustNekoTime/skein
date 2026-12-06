# M6b: сообщение между задачей и main через Chan.
fn main() {
  let ch: Chan[Int] = chan()
  let worker = spawn {
    send(ch, 41)
    send(ch, 1)
    0
  }
  println(recv(ch) + recv(ch) + await worker)
}

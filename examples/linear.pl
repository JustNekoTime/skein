# Linear-тип: значение обязано быть потреблено ровно один раз.
linear type Token = Token(u64)

fn consume(token: Token) -> u64 {
  match token {
    Token(id) => id
  }
}

fn main() {
  let token = Token(7u64)
  println(consume(token))
}

# match с литералами, guard и wildcard.
fn classify(n: Int) -> Str {
  match n {
    0 => "zero"
    x if x < 0 => "negative"
    _ => "positive"
  }
}

fn main() {
  println(classify(0))
  println(classify(-7))
  println(classify(42))
}

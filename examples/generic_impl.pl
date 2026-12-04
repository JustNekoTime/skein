# Generic impl и default-метод типажа.
trait Describe[T] {
  fn describe(x: T) -> Str
  fn greet(x: T) -> Str { "hi " + describe(x) }
}

impl Describe[Int] {
  fn describe(x: Int) -> Str { "int" }
}

impl[T: Describe] Describe[[T]] {
  fn describe(xs: [T]) -> Str { "list" }
}

fn main() {
  println(greet(1))
  println(describe([[1], [2]]))
}

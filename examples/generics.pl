# Generic-функции и встроенные trait-границы.
fn identity[T](x: T) -> T {
  x
}

fn pair[A, B](a: A, b: B) -> (A, B) {
  (a, b)
}

fn max_of[T: Ord](a: T, b: T) -> T {
  if compare(a, b) > 0 { a } else { b }
}

fn double[T: Add](x: T) -> T {
  add(x, x)
}

fn same[T: Eq](a: T, b: T) -> Bool {
  eq(a, b)
}

fn render[T: Show](x: T) -> Str {
  show(x)
}

fn main() {
  println(identity(42))
  println(identity("hello"))
  println(pair(1, "x"))
  println(max_of(3, 7))
  println(max_of("a", "b"))
  println(double(21))
  println(double("ab"))
  println(same(1, 1))
  println(same("a", "b"))
  println(render(123))
}

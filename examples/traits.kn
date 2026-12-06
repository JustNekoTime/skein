# Пользовательские типажи и impl'ы.
trait Pretty[T] {
  fn pretty(x: T) -> Str
}

impl Pretty[Int] {
  fn pretty(x: Int) -> Str { "int:{x}" }
}

impl Pretty[Str] {
  fn pretty(x: Str) -> Str { "str:{x}" }
}

type Color = Red | Green

trait Describe[T] {
  fn describe(x: T) -> Str
}

impl Describe[Color] {
  fn describe(color: Color) -> Str {
    match color {
      Red => "red"
      Green => "green"
    }
  }
}

fn render[T: Pretty](value: T) -> Str {
  pretty(value)
}

fn main() {
  println(render(42))
  println(render("hi"))
  println(describe(Red))
  println(describe(Green))
}

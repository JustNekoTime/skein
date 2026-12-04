# M10d: видимость функций, типов, типовых вариантов и типажей.
mod shapes {
  pub type Shape = Circle(Int) | Square(Int)

  pub trait Area[T] {
    fn area(value: T) -> Int
  }

  fn hidden_side() -> Int { 0 }

  pub fn describe(shape: Shape) -> Str {
    match shape {
      Circle(_) => "circle"
      Square(_) => "square"
    }
  }
}

use shapes::*

impl Area[Shape] {
  fn area(shape: Shape) -> Int {
    match shape {
      Circle(radius) => radius * radius * 3
      Square(side) => side * side
    }
  }
}

fn main() {
  let circle: Shape = Circle(2)
  let square: Shape = Square(3)
  let named: Shape = Square(3)
  println(area(circle))
  println(area(square))
  println(describe(named))
}

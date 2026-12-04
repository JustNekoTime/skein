# Нативные ADT и match.
type Shape = Circle(Int) | Rect(Int, Int)

fn area(shape: Shape) -> Int {
  match shape {
    Circle(r) => 3 * r * r
    Rect(w, h) => w * h
  }
}

fn main() -> Int {
  println(area(Circle(2)))
  println(area(Rect(3, 4)))
  0
}

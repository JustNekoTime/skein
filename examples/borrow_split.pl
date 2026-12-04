# Borrow splitting: независимые &mut на разные поля.
fn main() {
  let mut point = %{x: 1, y: 2}
  let x_ref = &mut point.x
  let y_ref = &mut point.y
  *x_ref := 10
  *y_ref := 20
  println(point.x)
  println(point.y)
}

# NLL-lite: временное заимствование заканчивается после statement.
fn add_one(x: &Int) -> Int {
  *x + 1
}

fn main() {
  let mut x = 1
  println(add_one(&x))
  x := 2
  println(x)
}

# Заимствование и разыменование.
fn add_one(x: &Int) -> Int {
  *x + 1
}

fn main() {
  let x = 41
  let r = &x
  println(add_one(r))
}

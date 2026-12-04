# Мутация через &mut.
fn main() {
  let mut x = 1
  {
    let r = &mut x
    *r := 42
  }
  println(x)
}

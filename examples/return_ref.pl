# M3c: возврат ссылки из ref-параметра.
fn identity_ref(x: &Int) -> &Int {
  x
}

fn main() {
  let x = 41
  let r = identity_ref(&x)
  println(*r)
}

# Option, for и ранний возврат из функции.
type Option[T] = None | Some(T)

fn find(xs: [Int], target: Int) -> Option[Int] {
  for x in xs {
    if x == target { return Some(x) }
  }
  None
}

fn main() {
  match find([1, 2, 3], 2) {
    Some(value) => println(value)
    None => println("not found")
  }

  match find([1, 2, 3], 9) {
    Some(value) => println(value)
    None => println("not found")
  }
}

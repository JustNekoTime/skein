# Нативный M4a: функции, рекурсия, if/while и печать Int.
fn factorial(n: Int) -> Int {
  if n <= 1 { 1 } else { n * factorial(n - 1) }
}

fn main() -> Int {
  println(factorial(5))

  let sum = 0
  let i = 1
  while i <= 5 {
    sum := sum + i
    i := i + 1
  }
  println(sum)

  0
}

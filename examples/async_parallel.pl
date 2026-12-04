# M6a: параллельные CPU-задачи.
fn burn(n: Int) -> Int {
  let i = 0
  let sum = 0
  while i < n {
    sum := sum + i
    i := i + 1
  }
  sum
}

fn main() {
  let a = spawn { burn(100000) }
  let b = spawn { burn(100000) }
  let c = spawn { burn(100000) }
  println(await a)
  println(await b)
  println(await c)
}

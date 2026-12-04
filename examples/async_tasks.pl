# M6a: spawn/await, async fn и таймер.
fn square(x: Int) -> Int { x * x }

async fn twice(x: Int) -> Int {
  x * 2
}

fn main() {
  let base = 10
  let a = spawn { square(base) }
  let b = spawn {
    sleep(5)
    7
  }
  println(await a + await b)
  println(await twice(21))
}

# Golden grammar coverage.
trait Render[T] {
  fn render(x: T) -> Str
}

impl Render[Int] {
  fn render(x: Int) -> Str { "int:{x}" }
}

type Option[T] = None | Some(T)
type Pair[A, B] = %{ first: A, second: B }
linear type Token = %{ id: u64 }

mod logic {
  rel edge(Str, Str)
  fact edge("a", "b")
  fact edge("b", "c")
  rel path(A: Str, B: Str) {
    edge(A, B)
    or (path(A, M) and path(M, B))
  }
  table path/2
}

use logic::edge
use logic::*

async fn identity[T](x: T) -> T {
  x
}

fn main(args: [Str]) {
  let xs = [1, 2, 3]
  let rec = %{ name: "Ada", age: 36 }
  let mut i = 0
  while i < len(xs) {
    i := i + 1
  }
  for x in xs {
    if x > 1 {
      print(x)
    } else {
      print(0)
    }
  }
  match rec {
    %{ name, age } if age > 0 => println(name)
    _ => println("?")
  }
  let f = (x -> x + 1)
  let n = f(41)
  let r = &rec
  let v = *r
  let t = spawn { identity(1) }
  let got = await t
  let opts = [Some(1), None]
  let b = b"\x00\x01"
  let s = "value={n} {v}"
  println(query path("a", ?who))
  println(solve path("a", "c"))
  println(got)
  println(len(opts))
  println(len(b))
  println(s)
}

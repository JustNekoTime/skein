# Нативные Str-значения и списки.
fn main() -> Int {
  println("hello" + ", " + "world")

  let measured = "hello" + ", " + "world"
  println(len(measured))

  let names = ["Ada", "Bob"]
  for name in names {
    println(name)
  }

  println("hello, world" == "hello, world")
  0
}

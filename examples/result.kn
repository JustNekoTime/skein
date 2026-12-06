# Result и оператор `?`.
type Result[T, E] = Ok(T) | Err(E)

fn parse(n: Int) -> Result[Int, Str] {
  if n < 0 { Err("negative") } else { Ok(n) }
}

fn doubled(n: Int) -> Result[Int, Str] {
  let x = parse(n)?
  Ok(x * 2)
}

fn main() {
  match doubled(5) {
    Ok(value) => println(value)
    Err(error) => println("error: {error}")
  }

  match doubled(-1) {
    Ok(value) => println(value)
    Err(error) => println("error: {error}")
  }
}

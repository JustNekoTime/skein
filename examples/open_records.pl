# Row-полиморфные открытые записи.
fn name_of[R](person: %{name: Str, ..R}) -> Str {
  person.name
}

fn main() {
  println(name_of(%{name: "Ada", age: 36}))
  println(name_of(%{name: "Bob"}))
}

# Вложенный borrow splitting по полям и индексам.
fn main() {
  let mut user = %{profile: %{name: "Ada", age: 1}}
  let name = &mut user.profile.name
  let age = &mut user.profile.age
  *name := "Bob"
  *age := 42

  let mut xs = [1, 2]
  let first = &mut xs[0]
  let second = &mut xs[1]
  *first := 10
  *second := 20

  println(user.profile.name)
  println(user.profile.age)
  println(xs[0])
  println(xs[1])
}

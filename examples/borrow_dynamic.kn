# Динамический индекс в borrow splitting и ссылка на символ строки.
fn main() {
  let mut users = [%{name: "Ada"}, %{name: "Bob"}]
  let i = 1
  let name = &mut users[i].name
  *name := "Cid"
  println(users[1].name)

  let text = "hello"
  let c = &text[1]
  println(*c)
}

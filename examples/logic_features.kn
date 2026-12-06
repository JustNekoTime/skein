# M5: cut, negation-as-failure, is и typed solutions.
rel parent(Str, Str)
fact parent("Alice", "Bob")
fact parent("Bob", "Carol")

rel parent_num(Int)
fact parent_num(3)

rel first_child(Who: Str) {
  parent(Who, B) and !
}

rel doubled(X: Int, Y: Int) {
  parent_num(X)
  and Y is X * 2
}

rel no_zeds() {
  not parent("Zed", "Bob")
}

fn main() {
  solve first_child(?who) | each (sol -> println(sol.who))
  query doubled(?x, ?y) | each (sol -> println(sol.x + sol.y))
  solve no_zeds() | each (sol -> println("no zeds"))
}

# M5: грамматика как Datalog-отношения + таблизированный разбор.
rel token(Int, Str)
fact token(1, "num")
fact token(2, "+")
fact token(3, "num")

rel num(Start: Int, End: Int) {
  token(Start, "num") and End is Start + 1
}

rel plus(Start: Int, End: Int) {
  token(Start, "+") and End is Start + 1
}

rel expr(Start: Int, End: Int) {
  num(Start, End)
  or (expr(Start, Mid) and plus(Mid, Next) and expr(Next, End))
}

table expr/2

fn main() {
  solve expr(1, ?end) | each (sol -> println(sol.end))
}

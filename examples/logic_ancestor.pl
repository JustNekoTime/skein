# M5: таблизированный ancestor (SLG-подобный fixpoint).
rel parent(Str, Str)

fact parent("Alice", "Bob")
fact parent("Bob", "Carol")

rel ancestor(A: Str, B: Str) {
  parent(A, B)
  or (parent(A, M) and ancestor(M, B))
}

table ancestor/2

fn main() {
  solve ancestor("Alice", ?who)
    | each (sol -> println(sol.who))
}

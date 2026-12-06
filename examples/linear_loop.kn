# Linear-значение можно потребить на выходе из `while true`.
linear type Ticket = %{ id: u64 }

fn consume(ticket: Ticket) -> u64 {
  match ticket {
    %{id} => id
  }
}

fn main() {
  let ticket: Ticket = %{id: 42u64}
  while true {
    println(consume(ticket))
    break
  }
}

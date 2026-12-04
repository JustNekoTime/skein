# Linear-запись: аннотация сохраняет линейность.
linear type Ticket = %{ id: u64 }

fn consume(ticket: Ticket) -> u64 {
  match ticket {
    %{id} => id
  }
}

fn main() {
  let ticket: Ticket = %{id: 7u64}
  println(consume(ticket))
}

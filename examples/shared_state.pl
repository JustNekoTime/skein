# M6-polish: Mutex, RwLock и Shared между задачами.
fn main() {
  let counter: Mutex[Int] = mutex(0)
  let a = spawn {
    mutex_update(counter, (x -> x + 1))
    0
  }
  let b = spawn {
    mutex_update(counter, (x -> x + 1))
    0
  }
  await a
  await b
  println(mutex_get(counter))

  let text: RwLock[Str] = rwlock("init")
  rw_write(text, "hello")
  println(rw_read(text))

  let immutable: Shared[Str] = shared("shared")
  println(shared_get(immutable))
}

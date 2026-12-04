# Перегрузка sum/abs/int/float для Int и Float.
fn magnitude[T: Num](x: T) -> T { abs(x) }
fn total[T: Sum](xs: [T]) -> T { sum(xs) }

fn main() {
  println(abs(-3.5))
  println(sum([1.5, 2.5]))
  println(int(2.9))
  println(float(2))
  println(int("42"))
  println(magnitude(-7.5))
  println(total([1, 2, 3]))
}

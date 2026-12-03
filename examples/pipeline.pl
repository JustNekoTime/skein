# Пайплайн: нечётные числа, удвоенные, сумма.
fn total(xs: [Int]) -> Int {
  xs
    | where \odd
    | map (2 *)
    | sum
}

fn main() {
  let xs = [1, 2, 3, 4, 5]
  let result = xs | total
  println("result = {result}")
}

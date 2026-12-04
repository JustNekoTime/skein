# M7: калькулятор-парсер выражений с +, -, *, / и скобками.
# Запуск: pl run examples/calculator.pl "2 + 3 * (4 - 1)"
type Token = Num(Int) | Plus | Minus | Star | Slash | LParen | RParen

type Expr = Lit(Int) | Neg(Expr) | Add(Expr, Expr) | Sub(Expr, Expr) | Mul(Expr, Expr) | Div(Expr, Expr)

fn digit_value(ch: Char) -> Int {
  match ch {
    '0' => 0
    '1' => 1
    '2' => 2
    '3' => 3
    '4' => 4
    '5' => 5
    '6' => 6
    '7' => 7
    '8' => 8
    '9' => 9
    _ => panic("not a digit")
  }
}

fn number(chars: [Char], value: Int) -> (Int, [Char]) {
  match chars {
    [ch, ..rest] if ch >= '0' && ch <= '9' => number(rest, value * 10 + digit_value(ch))
    remaining => (value, remaining)
  }
}

fn tokenize(chars: [Char]) -> [Token] {
  match chars {
    [] => []
    [ch, ..rest] => {
      if ch == ' ' {
        tokenize(rest)
      } else if ch >= '0' && ch <= '9' {
        match number(rest, digit_value(ch)) {
          (value, remaining) => [Num(value)] + tokenize(remaining)
        }
      } else {
        match ch {
          '+' => [Plus] + tokenize(rest)
          '-' => [Minus] + tokenize(rest)
          '*' => [Star] + tokenize(rest)
          '/' => [Slash] + tokenize(rest)
          '(' => [LParen] + tokenize(rest)
          ')' => [RParen] + tokenize(rest)
          _ => panic("bad char")
        }
      }
    }
  }
}

fn parse_factor(tokens: [Token]) -> (Expr, [Token]) {
  match tokens {
    [Num(value), ..rest] => (Lit(value), rest)
    [Minus, ..rest] => match parse_factor(rest) {
      (expr, after) => (Neg(expr), after)
    }
    [LParen, ..rest] => match parse_expr(rest) {
      (expr, after) => match after {
        [RParen, ..tail] => (expr, tail)
        _ => panic("expected )")
      }
    }
    _ => panic("expected number or (")
  }
}

fn make_mul(left: Expr, parsed: (Expr, [Token])) -> (Expr, [Token]) {
  match parsed {
    (right, rest) => parse_term_tail(Mul(left, right), rest)
  }
}

fn make_div(left: Expr, parsed: (Expr, [Token])) -> (Expr, [Token]) {
  match parsed {
    (right, rest) => parse_term_tail(Div(left, right), rest)
  }
}

fn parse_term_tail(left: Expr, tokens: [Token]) -> (Expr, [Token]) {
  match tokens {
    [Star, ..rest] => make_mul(left, parse_factor(rest))
    [Slash, ..rest] => make_div(left, parse_factor(rest))
    remaining => (left, remaining)
  }
}

fn parse_term(tokens: [Token]) -> (Expr, [Token]) {
  match parse_factor(tokens) {
    (left, rest) => parse_term_tail(left, rest)
  }
}

fn make_add(left: Expr, parsed: (Expr, [Token])) -> (Expr, [Token]) {
  match parsed {
    (right, rest) => parse_expr_tail(Add(left, right), rest)
  }
}

fn make_sub(left: Expr, parsed: (Expr, [Token])) -> (Expr, [Token]) {
  match parsed {
    (right, rest) => parse_expr_tail(Sub(left, right), rest)
  }
}

fn parse_expr_tail(left: Expr, tokens: [Token]) -> (Expr, [Token]) {
  match tokens {
    [Plus, ..rest] => make_add(left, parse_term(rest))
    [Minus, ..rest] => make_sub(left, parse_term(rest))
    remaining => (left, remaining)
  }
}

fn parse_expr(tokens: [Token]) -> (Expr, [Token]) {
  match parse_term(tokens) {
    (left, rest) => parse_expr_tail(left, rest)
  }
}

fn eval(expr: Expr) -> Int {
  match expr {
    Lit(value) => value
    Neg(value) => 0 - eval(value)
    Add(left, right) => eval(left) + eval(right)
    Sub(left, right) => eval(left) - eval(right)
    Mul(left, right) => eval(left) * eval(right)
    Div(left, right) => {
      let divisor = eval(right)
      if divisor == 0 { panic("division by zero") } else { eval(left) / divisor }
    }
  }
}

fn main(args: [Str]) {
  let source = match args {
    [source, ..] => source
    [] => "1 + 2 * (3 - 4)"
  }
  let tokens = tokenize(chars(&source))
  println(source)
  match parse_expr(tokens) {
    (expr, rest) => match rest {
      [] => println(eval(expr))
      _ => panic("unexpected tokens")
    }
  }
}

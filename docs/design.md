# PL — дизайн языка программирования

**Версия:** 0.76 (черновик)
**Статус:** фундаментальные решения зафиксированы; открытые вопросы — в §12
**Рабочее имя:** PL (будет заменено)

---

## 0. Кратко

PL — нативный язык общего назначения для CLI-утилит, компиляторов/парсеров,
безопасного патчинга бинарников и автоматизации. Сочетает конкатенативную
модель вычислений с пайплайн-синтаксисом, статическими стек-эффектами,
линейными типами, заимствованием в духе Rust и полноценной логической
подсистемой.

Компилятор — на Rust, бэкенд — Cranelift. Целевые платформы — Linux
x86-64 и ARM64. Рантайм не использует libc: только системные вызовы,
статический ELF, никаких динамических зависимостей.

```text
fn main(args: [Str]) -> Result[(), Error] {
  let path = args.require(1)?
  let data = fs::read(path)?

  let crc = data
    | chunks(4)
    | map \le_u32
    | fold(0, \xor)

  println("crc = {crc:08x}")
  Ok(())
}
```

### Решения, зафиксированные интервью

| Вопрос | Решение |
|---|---|
| Тип | Язык программирования общего назначения |
| Отношение к Flint | Полностью свой рантайм |
| Парадигмы | Конкатенативная, векторная, императивная, логическая |
| Синтаксис | Пайплайны; собственный; ASCII + Unicode-алиасы |
| Реализация | Rust |
| Типы | Статический вывод; линейные типы; стек-эффекты |
| Память | Заимствование (Rust-модель), без GC |
| Исполнение | Нативная компиляция через Cranelift |
| Линковка | Собственный минимальный ELF-линкер |
| Платформы | Linux x86-64 + ARM64 |
| Логика | A+ гибрид: Prolog-термы, DFS, cut, опциональная табилизация |
| Граница логики | Только чистые термы; I/O и линейные ресурсы снаружи |
| Ошибки | `Result[T, E]` + `?`; паника только на баги |
| Типажи | Встроенные + пользовательские `trait`/`impl` (один параметр, concrete impl) |
| Записи | Структурные |
| FFI | Только системные вызовы, без C ABI |
| Параллелизм | Async + multicore, work-stealing |
| Потоки | Явные `Send`/`Sync`, `Mutex` + каналы + `Shared` |
| `unsafe` | Отсутствует в пользовательском языке |
| Первый шаг | Дизайн-док, затем скелет компилятора |

---

## 1. Цели и не-цели

### Цели

1. Писать CLI-утилиты, парсеры, компиляторы и патчеры бинарников без боли.
2. Нативная производительность без GC и без libc.
3. Статическая безопасность: типы, линейность, заимствование, отсутствие
   `unsafe` в пользовательском коде.
4. Логика — полноценная подсистема языка, а не библиотека-прикрутка.
5. Читаемый пайплайн-синтаксис, не ломающий конкатенативную семантику.
6. Предсказуемая сборка: один статический ELF, ноль зависимостей в рантайме.
7. Хорошие диагностики и инструменты с первого дня.

### Не-цели v1

- C FFI и динамические библиотеки.
- Пользовательские lock-free структуры и сырые атомики (только stdlib).
- Self-hosting компилятора.
- Package registry и менеджер пакетов.
- LSP и IDE-интеграция.
- Зависимые типы.
- Полноценная макрос-система.
- JIT (REPL работает на интерпретаторе).

---

## 2. Принципы

1. **Одно ядро, два регистра.**
   Краткий регистр — тацитные стек-выражения, секции, операторы.
   Словесный регистр — именованные locals, декларации, типы, модули.
   Оба элаборируются в один core IR.

2. **Пайплайн = конкатенация.**
   `a | f | g` — это `a f g` с визуальными границами стек-эффектов.
   Пайплайн не является отдельной семантикой.

3. **Типы до кода.**
   Сначала вывод стек-эффектов и типов, затем линейность и заимствование,
   только потом кодогенерация.

4. **Безопасность по умолчанию.**
   Пользователь не пишет `unsafe`. Низкоуровневые операции (mmap, syscalls,
   указатели) инкапсулированы в доверенном рантайме и stdlib.

5. **Логика чистая.**
   Отношения работают только с неизменяемыми термами. I/O, изменяемое
   состояние и линейные ресурсы — только снаружи, через `solve`/`query`.

6. **Никакой скрытой машинерии.**
   Нет GC, нет скрытых аллокаций в горячих местах, нет исключений,
   нет динамической линковки. Всё, что стоит денег, видно в типе или в коде.

7. **Ошибки — часть типа.**
   Ожидаемые ошибки возвращаются через `Result`; паника означает баг
   и завершает процесс.

8. **Инструменты с первого дня.**
   Форматтер, тест-раннер и REPL проектируются вместе с языком, а не после.

---

## 3. Модель вычислений

### 3.1 Пайплайн и стек

```text
a | f | g          ≡   a f g
x | add(1)         ≡   x 1 add
xs | map (2 *)     ≡   xs [x -> x * 2] map
```

- Значение в пайплайне уже лежит на стеке.
- Явные аргументы вызова пушатся слева направо поверх него.
- Слово — функция со стек-эффектом.
- `|` — синтаксическая граница; компилятор проверяет, что эффект
  предыдущей ступени совместим со входом следующей.

Стек-эффекты записываются с row-переменной:

```text
sum   : (..a [Int] -- ..a Int)
map   : (..a [T] (T -> U) -- ..a [U])
where : (..a [T] (T -> Bool) -- ..a [T])
add   : (..a Int Int -- ..a Int)
```

`..a` — «остаток стека», полиморфный по строке. Это даёт композицию
слов без знания полного контекста.

### 3.2 Два регистра

Краткий регистр:

```text
xs | where \odd | map (2 *) | sum
```

Словесный регистр:

```text
fn total(xs: [Int]) -> Int {
  xs
    | where \odd
    | map (x -> x * 2)
    | sum
}
```

Внутри функции `xs` — именованный local. Компилятор элаборирует его
в стек-слот; в core IR оба примера выглядят одинаково.

Правила:

- `\word` — функция как значение (не вызов).
- `(2 *)` — секция, сахар для `(x -> x * 2)`.
- `(+)` — оператор как функция.
- Голое слово в позиции команды — вызов; в позиции аргумента требуется
  `\word` или лямбда. Это убирает неоднозначность.

### 3.3 Соглашение о вызовах

```text
f(a, b)       → push a; push b; call f
f()           → call f
x | f(a)      → push x; push a; call f
x | f         → push x; call f
```

Результат слова заменяет потреблённые значения на стеке. Для нескольких
результатов используется tuple или несколько слов подряд.

---

## 4. Синтаксис

### 4.1 Лексика

- Комментарии: `# ...` до конца строки; блочные `#- ... -#` (вложенные).
- Идентификаторы: `[a-z][a-z0-9_]*`; типы: `[A-Z][A-Za-z0-9_]*`.
- Модули: `foo::bar`, файлы — `src/foo.kn`.
- Пробелы и переводы строк значимы только как разделители.
- Точка с запятой не нужна; выражения разделяются переводами строк
  или `;` внутри одной строки.

### 4.2 Литералы

```text
42               # Int (i64)
42u8             # u8
42i32            # i32
0xFF             # hex
0b1010           # binary
1_000_000        # underscores
1.5              # Float (f64)
1.5f64           # явный f64
1e9              # Float
true / false
'ж'              # Char (Unicode scalar)
"привет"         # Str (UTF-8)
b"\x7fELF"       # Bytes
[1, 2, 3]        # List
%{name: "x"}     # record (structural)
(a, b)           # tuple
()               # unit
```

Интерполяция строк: `"crc = {crc:08x}"`; литеральные `{` и `}` — `{{`, `}}`.

`Str` — всегда валидный UTF-8. Индексация байтовая (`s.byte(i)`), итерация —
по `Char` (`s.chars()`); графемные кластеры появятся позже. Для сырых данных
есть отдельный `Bytes`.

### 4.3 Функции, локальные имена, управление

```text
fn add(x: Int, y: Int) -> Int {
  x + y
}

fn identity[T](x: T) -> T { x }

fn max_of[T: Ord](a: T, b: T) -> T {
  if compare(a, b) > 0 { a } else { b }
}

fn main() {
  let xs = [1, 2, 3]
  let mut total = 0
  for x in xs {
    total := total + x
  }
  println("{total}")
}
```

- `let` — неизменяемая привязка, `let mut` — изменяемая.
- `let x: Type = ...` — явная аннотация (нужна для linear-записей).
- `:=` — присваивание; `==` — равенство; `=` — только в `let` и паттернах.
- `if cond { ... } else { ... }` — выражение.
- `while cond { ... }`, `for x in xs { ... }`.
- `return expr`, `break`, `continue`.
- `match expr { pattern => expr, ... }`.
- Паттерны: литералы, `_`, `[]`, `[h, ..t]`, `%{name, age}`, `Type(x)`,
  `A | B`, guard `pattern if cond`.
- `expr?` — распространение `Result`/`Option`.
- `&expr` / `&mut expr` — заимствование; `*expr` — разыменование.
- Ссылки в типах: `&T`, `&mut T`, `&'a T`, `&'a mut T`.
- Лайфтаймы объявляются в сигнатуре: `fn id['a](x: &'a Int) -> &'a Int`.
- `linear type` — значение обязано быть потреблено ровно один раз.

```text
fn classify(n: Int) -> Str {
  match n {
    0 => "zero"
    x if x < 0 => "negative"
    _ => "positive"
  }
}
```

### 4.4 Типы

```text
type Option[T] = None | Some(T)
type Result[T, E] = Ok(T) | Err(E)

type Header = %{
  magic: u32,
  version: u16,
  entry: u64,
}

type Expr =
  Num(Int)
  | Add(Expr, Expr)
  | Sub(Expr, Expr)
```

- ADT — номинальные, с параметрами.
- Конструкторы пишутся с заглавной буквы (`Some`, `Ok`, `Red`);
  nullary-конструктор в паттерне — просто `None` или `Red`, без скобок.
- Записи — структурные; literals `%{...}`.
- Открытые записи: `%{name: Str, ..R}`; row-переменная `R` объявляется
  в списке параметров типа и позволяет передавать записи с лишними полями.
- Алиасы: `type Name = ...`.
- Дженерики: `[T]`.
- Встроенные типажи: `Eq`, `Ord`, `Show`, `Add`, `Sub`, `Mul`, `Div`,
  `Index`, `Iter`, `Send`, `Sync`.
- Пользовательские `trait`/`impl`: один параметр типа, concrete impl'ы,
  уникальные имена методов; вызовы методов — по имени, диспетчеризация
  динамическая по runtime-типу.
- `Send`/`Sync` — **явные** маркерные типажи: тип не становится
  потокобезопасным автоматически. Пометка `@send` / `@sync` над объявлением
  типа включает проверку полей и генерирует маркерную реализацию; атрибуты
  можно совмещать. Компилятор проверяет структуру, `unsafe` не нужен.

```text
@send
type Job = %{ id: u64, payload: Bytes }

@send @sync
type Config = %{ name: Str }
```

- Ограничения в сигнатурах по-прежнему пишутся как `T: Send` / `T: Sync`.
- Ограничения: `fn contains[T: Eq](xs: [T], x: T) -> Bool`.
- Generic-функции: `fn identity[T](x: T) -> T`, `fn max_of[T: Ord](a: T, b: T) -> T`.
- Границы могут быть встроенными или пользовательскими типажами;
  вызовы вроде `compare`, `add`, `eq`, `show`, `pretty` проверяются
  солвером границ и наличием `impl`.

```text
trait Pretty[T] {
  fn pretty(x: T) -> Str
}

impl Pretty[Int] {
  fn pretty(x: Int) -> Str { "int:{x}" }
}

fn render[T: Pretty](x: T) -> Str { pretty(x) }
```
- Числа: `i8/i16/i32/i64`, `u8/u16/u32/u64`, `Int = i64`, `Float = f64`.
  Ширина задаётся суффиксом (`42u8`, `1.5f64`) или контекстом; по умолчанию
  `i64`/`f64`.
- `Bool`, `Char`, `Str`, `Bytes`, `List[T]`, `Map[K, V]`, `Option[T]`,
  `Result[T, E]`, `Task[T]`, `Mutex[T]`, `RwLock[T]`, `Chan[T]`, `Shared[T]`.

### 4.5 Линейность

По умолчанию типы **аффинные**: значение можно не использовать, компилятор
вставит `Drop`. Тип можно пометить как **линейный**:

```text
linear type Transaction = ...

fn commit(t: Transaction) -> Result[(), Error] { ... }
fn abort(t: Transaction) -> Result[(), Error] { ... }
```

Для линейного значения компилятор требует ровно одного потребления:
нельзя забыть, нельзя скопировать, нельзя использовать дважды.
`File` по умолчанию аффинный (авто-close в `Drop`); `MappedFile`
с отложенным flush — линейный.

### 4.6 Логика

```text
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
```

- `rel` — объявление отношения; параметры типизированы.
- `fact` — факт; `rel { ... }` — клаузы.
- `and`, `or`, `not`, `!` (cut).
- `?name` — логическая переменная; в решении это поле записи.
- `solve goal` возвращает `Stream[Solution]`; `Solution` типизирован:
  для `?who: Str` поле `who: Str`.
- `table rel/arity` включает SLG-табилизацию.
- `query goal` — сахар для табильного запроса.
- Отношения чистые: без I/O, мутаций и линейных значений.

### 4.7 Async

```text
async fn fetch(url: Str) -> Result[Bytes, Error] {
  let conn = net::connect(url)?
  let data = await conn.read_all()?
  Ok(data)
}

fn main() -> Result[(), Error] {
  let t = spawn {
    sleep(1s)
    println("tick")
  }
  await t
  Ok(())
}
```

- `async fn` возвращает `Task[T]`.
- `spawn { ... }` создаёт задачу; замыкание и результат должны быть
  `Send + 'static` (границы проверяются явно).
- `await task` — приостановка до результата; задача может мигрировать
  между воркерами.
- Work-stealing executor: N воркеров (авто по CPU или `--threads N`),
  отдельный epoll-реактор и таймеры.
- Запрещено держать заимствование через `await` (v1).
- Для общего состояния — `Mutex[T]`, `RwLock[T]`, `Chan[T]`, `Shared[T]`;
  сырые атомики остаются внутри stdlib.
- Блокирующие syscalls в async-задачах запрещены; только async API.
- `select` — позже.

### 4.8 Модули

```text
mod elf {
  pub fn header(bytes: &Bytes) -> Result[Header, Error] { ... }
}

use elf::header
```

- `mod` — вложенный модуль; файлы — модули по пути.
- `pub` — экспорт.
- Манифест `pl.toml` (имя будет уточнено).
- Пакетный менеджер — позже; локальные path-зависимости — в v1.

### 4.9 Грамматика (эскиз)

```ebnf
program     = item*
item        = attribute* (fn_decl | type_decl | trait_decl | impl_decl
            | rel_decl | fact_decl | mod_decl | use_decl)
attribute   = "@" ident

trait_decl  = "trait" ident type_params? "{" trait_method* "}"
trait_method= "fn" ident "(" params? ")" ("->" type)?
impl_decl   = "impl" ident "[" type_args "]" "{" fn_decl* "}"

fn_decl     = "pub"? "async"? "fn" ident type_params? "(" params? ")"
              ("->" type)? block
type_params = "[" type_or_lifetime ("," type_or_lifetime)* "]"
type_or_lifetime = type_param | lifetime
lifetime    = "'" ident
type_param  = ident (":" ident ("+" ident)*)?
params      = param ("," param)*
param       = ident ":" type
block       = "{" stmt* "}"

stmt        = let_stmt | assign_stmt | expr | if_expr
            | while_stmt | for_stmt | return_stmt
let_stmt    = "let" "mut"? ident (":" type)? "=" expr
assign_stmt = ident ":=" expr
while_stmt  = "while" expr block
for_stmt    = "for" ident "in" expr block
return_stmt = "return" expr?

expr        = pipeline
pipeline    = infix ("|" infix)*
infix       = unary (binop unary)*
unary       = ("-" | "not" | "await" | "*") unary
            | "&" "mut"? unary | "spawn" block | postfix
postfix     = primary ("?" | "." ident | "(" args? ")" | "[" expr "]")*
primary     = literal | ident | "\\" ident | "(" expr ")"
            | "[" list "]" | "%{" record "}" | "{" block "}"
            | "match" expr "{" arms "}" | "if" expr block ("else" block)?

type_decl   = "linear"? "type" ident ("[" type_params "]")? "=" type
type        = ident ("[" type_args "]")?
            | "&" lifetime? "mut"? type
            | "[" type "]" | "%{" fields ("," ".." ident?)? "}"
            | type "|" type
```

Грамматика — ориентир, не финальная спецификация.

---

## 5. Семантика

### 5.1 Вычисление

- Порядок вычисления — слева направо, сверху вниз.
- Стек — основной носитель промежуточных значений.
- Локальные имена — сахар над стек-слотами; компилятор решает, что
  остаётся на стеке, а что уходит в регистры/память.
- Функции — слова; рекурсия разрешена; хвостовые вызовы оптимизируются
  (TCO) в v1.
- Замыкания — явные лямбды; захват по значению или по ссылке
  (по ссылке — с проверкой лайфтайма).

### 5.2 Вывод типов

Пайплайн проходов:

1. Desugar: пайплайны, секции, `for`, `?`, строковая интерполяция.
2. Name resolution.
3. Вывод стек-эффектов и HM-типов; row-полиморфизм для стека.
4. Разрешение типажей и дженериков.
5. Проверка явных `Send`/`Sync`: структура полей, границы `spawn`.
6. Проверка линейности.
7. Проверка заимствований.
8. Drop elaboration.
9. Мономорфизация.
10. Lowering в core IR.
11. Кодогенерация.

Особенности:

- Именованные функции получают стек-эффект из сигнатуры.
- Тацитные слова выводятся; ошибки показывают ожидаемый и фактический
  эффект.
- Полиморфизм — let-полиморфизм + мономорфизация.
- Перегрузка операторов — только для встроенных типов через встроенные
  типажи; пользовательские `impl` не перегружают `+`/`==`.
- Циклические зависимости типов разрешены через ADT/Box.
- **M2a реализовано:** HM-вывод, ADT/записи/алиасы, полиморфные builtin'ы,
  numeric suffixes, `pl check`. Пайплайны типизируются value-threaded:
  значение подаётся первым аргументом следующей ступени.
- **M2b реализовано:** generic-функции с явными параметрами типа,
  встроенные trait-границы (`Eq`, `Ord`, `Show`, `Add`, ...), rigid
  type vars и солвер границ; методы `eq`, `compare`, `add`, `show`.
- **M2c реализовано:** row-полиморфные открытые записи
  (`%{name: Str, ..R}`), проверка исчерпывающности `match` для Bool,
  ADT и списков.
- **M2d реализовано:** пользовательские `trait`/`impl` (один параметр,
  concrete impl), trait-границы, динамическая диспетчеризация методов.
- **M2e реализовано:** row-полиморфные стек-эффекты пайплайнов
  (значения копятся на стеке, `..a` сохраняется), generic `impl`
  с bounds, default-методы типажей, перегрузка
  `sum`/`abs`/`int`/`float` через встроенные `Num`/`Sum`/`ToInt`/`ToFloat`.
  Модульная видимость `mod`/`use` вынесена в полировку.

### 5.3 Линейность и заимствование

Правила v1:

1. `&T` — разделяемая ссылка, `&mut T` — эксклюзивная.
2. Время жизни выводится; явные `'a` — опционально, для сложных случаев.
3. Нельзя вернуть ссылку на локальное значение.
4. Нельзя сохранить ссылку в объекте, который живёт дольше заимствования.
5. Нельзя держать заимствование через `await`.
6. Нет самоссылающихся структур.
7. Линейное значение можно заимствовать; заимствование его не потребляет.
8. `&mut` не может сосуществовать с другими ссылками на тот же объект.
9. Нет `unsafe`; все низкоуровневые операции — через безопасный API.
10. Аффинные значения автоматически дропаются; линейные — обязаны быть
    потреблены явно.

Упрощения v1 (по сравнению с Rust):

- Нет NLL в полном объёме: лексические области + базовый вывод.
- Нет borrow splitting по полям структур (можно добавить позже).
- Нет `Pin`; async-задачи владеют состоянием.

**M3a реализовано:** move-семантика для non-Copy, use-after-move,
shared/mut-заимствования с лексическим освобождением, запрет
конфликтующих заимствований, `&T`/`&mut T`/`*`, linear ADT с проверкой
ровно одного потребления, запрет возврата ссылок.

**M3b реализовано:** мерж move-состояния по `if`/`match`, запись через
`&mut` и `*r := ...`, linear-записи/алиасы через аннотацию
`let x: Ticket = ...`, консервативная проверка циклов.

**M3c реализовано:** возврат ссылок из ref-параметров с неявным
lifetime-elision; возврат ссылки на локальное значение запрещён.

**M3d реализовано:** явные `'a` для проверки возврата ссылок, NLL-lite
для временных заимствований, linear `File` API (`open`/`read`/`close`).

**M3e реализовано:** NLL для сохранённых прямых ссылок (release после
последнего использования), `create`/`write`/`close` для linear File,
запись содержимого на диск.

**M3f реализовано:** borrow splitting по полям верхнего уровня,
NLL-release для сохранённых полевых ссылок, `read_line`/`read_bytes`/`seek`.

**M3g реализовано:** NLL-release по последнему использованию в циклах,
копиях ссылок и сохранённых лямбдах; вложенный borrow splitting по
полям и литеральным индексам; запись в текущую позицию файла.

**M3h реализовано:** динамические индексы в borrow splitting, ссылки на
символы строк (только чтение), проверка утечек linear на `return`,
потребление linear в `while true { ...; break }`, файловые режимы
`append`/`truncate` и перезапись в текущей позиции.

Borrow checker v1 завершён. Остались необязательная полировка
(сложный control-flow, замыкания с linear, динамические индексы без
консервативного конфликта) и переход к нативному коду.

### 5.4 Логика

- Термы: атомы, числа, строки, списки, записи, переменные.
- Унификация с occurs check (в отличие от классического Prolog).
- Поиск: DFS, хронологический backtracking, trail.
- Cut `!` отсекает choicepoints в текущей клаузе.
- Negation as failure `not goal`; требует ground-аргументов в v1.
- Арифметика: `is` и чистые функции; неground-выражение — ошибка.
- Индексирование клауз по первому аргументу.
- Табилизация: SLG-резолюция, таблицы ответов; включается `table`.
- Типы: отношения типизированы; `solve` возвращает типизированную запись
  решения.
- Чистота: внутри отношений запрещены I/O, мутации, линейные значения.
- Реализация v1: отношения компилируются в клаузы для runtime-движка
  (не в машинный код); вызовы из нативного кода — через runtime API.
  Позже — нативная компиляция горячих отношений.
- **M5 реализовано:** `rel`/`fact`/`table`, `solve`, унификация с
  occurs check, DFS, cut, `not` с ground-check, `is`, индексирование
  клауз по первому аргументу, typed solutions (`Solution`-записи),
  наивная табилизация answer tables + fixpoint (`ancestor`, грамматика).
- Ограничение: таблизация использует SCC-level suspension/restraint,
  а не полный top-down per-call SLG; `query` sugar и модульная
  видимость — полировка.

### 5.5 Ошибки

- `Result[T, E]` для ожидаемых ошибок; `Option[T]` для отсутствия значения.
- `?` разворачивает `Ok`/`Some`, иначе возвращает `Err`/`None`.
- `panic(msg)` пишет в stderr и завершает процесс с кодом 101.
- Размотки стека и `catch` нет.
- `assert(cond, msg)` — паника при ложном условии.
- `From[E, F]` — встроенный типаж для конвертации ошибок в `?`.
- `main` может возвращать `Result[(), Error]`; рантайм печатает ошибку
  и выставляет код возврата.

### 5.6 Async и потоки

- `Task[T]` — stackless state machine; `await` потребляет handle.
- `spawn` создаёт задачу; замыкание и результат обязаны быть
  `Send + 'static`.
- Work-stealing executor: у каждого воркера свой deque, есть глобальная
  injector-очередь; задачи мигрируют между ядрами в точках `await`.
- `Send`/`Sync` — явные маркерные типажи. Тип не становится `Send`
  автоматически: `impl Send for T` разрешён, только если все поля `Send`;
  `impl Sync` — если все поля `Sync`. Компилятор проверяет структуру.
- `Task[T]: Send`, если `T: Send`; `spawn` требует `F: Send + 'static`.
- `Mutex[T]: Sync`, если `T: Send`; guard не является `Send` и не может
  пересекать `await`. `RwLock[T]` — аналогично. `Chan[T]: Send + Sync`,
  если `T: Send`. `Shared[T]` — атомарный refcount для иммутабельных данных,
  `Send + Sync` при `T: Send + Sync`.
- Реактор: отдельный I/O-поток с epoll; готовые задачи отправляются в
  injector-очередь. Таймеры — таймерное колесо реактора.
- Блокирующие syscalls в async-задачах запрещены; blocking pool — позже.
- Заимствования через `await` запрещены: состояние задачи владеет данными.
- Отмена задач и `select` — позже.
- Паника в любой задаче завершает процесс (`exit_group`).
- **M6 реализовано в интерпретаторе:** `spawn`/`await`, `async fn`
  (`Task[T]`), work-stealing пул (per-worker deque + steal) +
  `--threads N`, `sleep(ms)`, линейный `Task`, `Chan[T]`,
  `Mutex`/`RwLock`/`Shared` (get/set/update без guard-объектов) и
  блокирующий TCP API (`tcp_listen`/`tcp_accept`/`tcp_read_line`/...).
  Ограничения: задачи — OS-thread jobs, миграция не внутри await;
  нет epoll/nonblocking, отмены задач и native async.

---

## 6. Рантайм и ABI

### 6.1 Бинарник

- Статический ELF, без libc, без динамического линкера.
- M4b.2e: `_start` передаёт argc/argv в `__pl_entry`, который строит
  `[Str]` через `pl_args_list` и вызывает `main`; `panic` пишет в stderr
  и делает `exit(101)`. envp/auxv передаются с M10f.9.
- Кодогенерация Cranelift → object-файл → **собственный минимальный
  ELF-линкер** → статический ELF. Системный `ld` не используется.
- M4a: один RWX `PT_LOAD`; M4b.1 разделяет RX-код и RW-данные.
- M4b.2a: runtime-глобалы и bump-heap (16 MiB) — отдельный RW `PT_LOAD`
  по фиксированному адресу `0x01000000`.
  Section headers — M4c.
- Область линкера v1: наши собственные object-файлы, внутренние символы,
  базовые релокации x86-64 (`PC32`, `PLT32`, `64`, `32S`) и ARM64
  (`CALL26`, `JUMP26`, `ADR_PREL_PG_HI21`, `ADD_ABS_LO12_NC`,
  `LDST64_ABS_LO12_NC`). Без архивов, динамических символов, TLS,
  отладочных секций и C++-исключений.
- Рантайм-зависимостей нет: один самодостаточный бинарник.

### 6.2 Системные вызовы

- Только syscall-интерфейс; таблицы номеров для x86-64 и ARM64.
- Безопасные обёртки: `sys::read`, `sys::write`, `sys::openat`,
  `sys::mmap`, `sys::munmap`, `sys::clock_gettime`, `sys::getrandom`.
- Ошибки syscall → `Result[T, SysError]`; errno-подобные коды.
- Пользователь не видит указателей и `unsafe`.

### 6.3 Память

- Аллокатор потокобезопасный: per-thread кэши + глобальные `mmap`-арены
  с free-lists по size-классам; большие блоки — отдельные `mmap`.
- Без GC. Освобождение детерминированное: `Drop`/линейное потребление.
- `Box[T]`, `List[T]`, `Str`, `Bytes` владеют памятью.
- `Shared[T]` — атомарный refcount для иммутабельных данных; `Weak[T]` —
  позже. Циклы в owning-типах не собираются.

### 6.4 Паника

- `panic` → сообщение в stderr через `write`, затем `exit_group(101)`.
- Без размотки.
- Backtrace — shadow stack имён с file:line:column (M9);
  frame pointers/DWARF — M10.

### 6.5 Async- и multicore-рантайм

- Work-stealing executor: N воркеров (авто по доступным CPU или
  `--threads N`), у каждого свой deque; глобальная injector-очередь для
  миграции и пробуждений.
- Воркеры создаются через `clone(2)` с общими VM/FILES/THREAD-флагами,
  TLS и futex для парковки; отдельные trampoline'ы для x86-64 и ARM64.
- Отдельный I/O-поток-реактор: epoll + eventfd/pipe для пробуждений,
  таймерное колесо. Готовые задачи реактор отправляет в injector.
- `Task[T]` — конечный автомат, сгенерированный компилятором; handle
  можно `await` с любого воркера.
- `sleep`, `net`, `fs` — асинхронные обёртки над syscalls/реактором.
- Блокирующие syscalls в async-задаче запрещены на уровне API;
  blocking pool для файлов/процессов — позже.
- Аллокатор: per-thread кэши, глобальные арены, атомарные счётчики;
  пользователь не видит сырых атомиков.
- Паника в любом воркере — `exit_group`, без размотки.

### 6.6 Безопасный патчинг бинарников

```text
linear type MappedFile

fn patch_u32(map: &mut MappedFile, off: u64, value: u32) -> Result[(), Error]
fn flush(map: MappedFile) -> Result[(), Error]   # потребляет линейное значение
```

- `MappedFile` даёт checked-доступ к байтам; выход за границы — `Err`.
- `Bytes`/`BytesMut` — срезы с проверками.
- ELF-парсер — в stdlib (позже PE/Mach-O).
- Никаких сырых указателей в пользовательском коде.

---

## 7. Компилятор

### 7.1 Структура workspace (Rust)

```text
pl/
  Cargo.toml
  crates/
    pl-lexer/    # готово: токены, spans, лексер
    pl-ast/      # готово: общие узлы AST
    pl-parser/   # готово: рекурсивный спуск, диагностики
    pl-types/    # M2–M3h: HM, ADT, traits, records, move/linear/borrow/NLL
    pl-interp/   # M1: tree-walking интерпретатор
    pl-ir/       # M4a: core IR и lowering из AST
    pl-codegen/  # M4a: Cranelift, syscall-заглушки, ELF-линкер
    pl-cli/      # готово: lex / parse / check / run / build
    # планируется:
    pl-hir/      # desugar, resolution
    pl-linear/   # линейность, borrow check, drop
    pl-logic/    # типы отношений, компиляция клауз
    pl-linker/   # выделить ELF-линкер из pl-codegen
    pl-runtime/  # _start, syscalls, allocator, executor
    pl-driver/   # build pipeline
    pl-std/      # исходники stdlib на PL
  docs/
    design.md
  examples/
    hello.kn
    pipeline.kn
  tests/
```

### 7.2 Проходы

```text
source
  → lexer
  → parser (AST)
  → desugar (HIR)
  → resolve names
  → infer types + stack effects
  → resolve traits/generics
  → check explicit Send/Sync + spawn bounds
  → linearity check
  → borrow check
  → drop elaboration
  → monomorphize
  → lower to core IR
  → Cranelift IR
  → object
  → own ELF linker (relocations)
  → static ELF
```

- Диагностики: spans, коды ошибок, подсказки.
- REPL: интерпретатор по HIR, без JIT.
- Тесты: golden-тесты парсера/типов, property-тесты, runtime-тесты.
- Debug info: DWARF через Cranelift/Gimli — позже.
- Оптимизации: Cranelift opt levels, инлайнинг, TCO, dev/release профили.

### 7.3 Core IR

- M4a: регистровая IR с типизированными виртуальными регистрами,
  плоским списком инструкций и явными метками/переходами.
- Параметры и локальные значения — регистры; кодогенератор хранит их
  в стековых слотах Cranelift, поэтому SSA-phi не нужны.
- `ConstInt`/`ConstBool`/`Copy`/`Binary`/`Unary`/`Call`/`PrintStr`/
  `PrintInt`/`Jump`/`BrIf`/`Return`.
- Row-эффекты M2e реализованы в type checker/интерпретаторе; IR остаётся
  регистровой. Отдельный стековый lowering пайплайнов для native — позже.
- Полиморфизм уже мономорфизирован.
- Линейность и заимствования проверены; IR содержит drop-точки.
- Логические вызовы — runtime-интринсики.

---

## 8. Стандартная библиотека (v1)

- `core`: `Option`, `Result`, `List`, `Map`, `Str`, `Bytes`, числа,
  `Ordering`, `Range`.
- `io`: stdin/stdout/stderr, файлы, аргументы, env.
- `fs`: пути, директории, чтение/запись, mmap.
- `file`: linear `File`, `open`/`create`/`read`/`write`/`close`,
  `read_line`/`read_bytes`/`seek`/`append`/`truncate` (M3e–M3h).
- `sys`: безопасные syscall-обёртки.
- `text`: UTF-8, split/join, парсинг чисел, форматирование.
- `binary`: endian read/write, `u8..u64`, `Bytes`/`BytesMut`.
- `elf`: заголовок, секции, символы (для патчинга).
- `task`: `Task`, `spawn`, `sleep`; await — синтаксис языка.
- `sync`: `Mutex`, `RwLock`, `Chan`, `Shared`; сырые атомики — внутри.
- `async`: асинхронные обёртки I/O; `net` — позже.
- `logic`: `solve`, `query`, `table`.
- `test`: `assert`, `assert_eq`, `test`-блоки.
- `fmt`: `Show`, строковая интерполяция.
- `os`: процессы (`fork/exec/wait`), сигналы — позже.

---

## 9. Инструменты

CLI (имя будет уточнено):

```text
pl new <dir>
pl build [--release] [--target x86_64|aarch64]
skn run [--threads N] [args...]
pl test [--threads N]
pl fmt
pl repl
```

- `pl.toml` — манифест проекта.
- `--threads N` переопределяет авто-детект CPU; по умолчанию — все доступные.
- Форматтер — канонический стиль, без настроек в v1.
- Пакеты — локальные path-зависимости; registry позже.
- LSP — позже.
- Бенчмарки — позже.

---

## 10. Milestones

### M0 — Дизайн (текущий)

- [x] Интервью и фиксация решений.
- [x] Дизайн-док v0.60 (`@send`/`@sync`, M1, M1.5, M2a–M2e, M3a–M3h, M4, M5, M6, M7, M8, M9, аудит, M10a–f.40).
- [x] Ответы на фундаментальные вопросы §12.
- [x] Грамматика и примеры кода (`docs/grammar.md`, golden-тесты).

### M1 — Frontend + интерпретатор (готово)

- Lexer, parser, AST, диагностики.
- Tree-walking интерпретатор: литералы, пайплайны, функции, `let`,
  `if`, `match`, списки, строки.
- Golden-тесты.
- Acceptance: `hello world`, пайплайны, факториал, match на списках.
- Реализовано: `crates/pl-interp`, 27 тестов, `hello.kn` и `pipeline.kn`
  выполняются.

### M1.5 — Языковые удобства (готово)

- `for`, `while`, `break`, `continue`.
- ADT-конструкторы из `type`-объявлений; nullary-конструкторы
  (`None`, `Red`) и pattern matching.
- `Result`/`Option` и оператор `?` с ранним возвратом из функции.
- 36 тестов; примеры `loops.kn`, `adt.kn`, `result.kn`, `option.kn`.

### M2a — Типы (готово)

- HM-вывод с унификацией, ADT/записи/алиасы, полиморфные builtin'ы.
- Numeric suffixes (`1u8`, `1.5f64`), value-threaded типизация пайплайнов.
- `pl check`; 53 теста; все примеры типизируются.
- Ограничения: нет исчерпывающности `match`, закрытые записи, нет
  row-полиморфизма и generic-функций.

### M2b — Generics + traits (готово)

- Generic-функции с явными параметрами: `fn max_of[T: Ord](a: T, b: T) -> T`.
- Встроенные trait-границы: `Eq`, `Ord`, `Show`, `Add`, `Sub`, `Mul`, `Div`.
- Rigid type vars и солвер границ: нельзя специализировать `T`, нельзя
  вызвать `compare` для типа без `Ord`.
- Runtime-методы `eq`, `compare`, `add`, `sub`, `mul`, `div`, `show`.
- 61 тест; пример `generics.kn`.
- Ограничения: пользовательские `trait`/`impl` и row-полиморфные
  стек-эффекты ещё не реализованы.

### M2c — Open records + exhaustiveness (готово)

- Row-полиморфные открытые записи: `fn name_of[R](r: %{name: Str, ..R}) -> Str`.
- Унификация «открытая запись ↔ закрытая запись» с лишними полями.
- Проверка исчерпывающности `match`: Bool, ADT, списки; guards не считаются.
- 69 тестов; пример `open_records.kn`.
- Ограничения: объединение двух открытых записей с разными полями пока
  ограничено; row-стек-эффекты ещё не реализованы.

### M2d — User traits + impls (готово)

- Пользовательские `trait Name[T]` и concrete `impl Trait[Type]`.
- Trait-границы в generic-функциях; солвер проверяет наличие impl.
- Динамическая диспетчеризация методов по runtime-типу; ADT-варианты
  отображаются на имя ADT.
- 76 тестов; пример `traits.kn`.
- Ограничения: generic `impl`, default-методы, associated types,
  перегрузка операторов пользовательскими impl'ами — позже.

### M2e — Stack effects + generic impls (готово)

- Пайплайны типизируются как стек-эффекты над row-переменной `..a`:
  первый stage кладёт значение, последующие функции потребляют верхние
  значения, явные аргументы пушатся слева направо. В конце на стеке
  должен остаться ровно один результат; ошибки показывают эффект.
- `CheckOutput.effects` и `pl check --effects` печатают
  `(..a Inputs -- ..a Output)`.
- Generic `impl[T: Bound] Trait[Pattern]`, рекурсивный матчинг impl'ов
  и bounds; default-методы типажей с проверкой тела.
- `sum: [T] -> T` (`Sum`), `abs: T -> T` (`Num`),
  `int`/`float` через `ToInt`/`ToFloat`.
- 174 теста; примеры `stack_effects.kn`, `generic_impl.kn`,
  `numeric_overload.kn`.
- Acceptance выполнен: понятные ошибки стек-эффектов и типизация
  generic-кода. Модульная видимость `mod`/`use` — отдельная полировка.

### M3a — Move + linear + borrow (готово)

- Move-семантика для non-Copy, use-after-move.
- `&T`/`&mut T`, `*`, лексические заимствования, конфликты `&`/`&mut`.
- `linear type` для ADT: ровно одно потребление, ошибка при утечке.
- Запрет возврата ссылок и перемещения из-под ссылки.
- 89 тестов; примеры `borrow.kn`, `linear.kn`.

### M3b — Branch merge + &mut + linear records (готово)

- Мерж move-состояния по `if`/`match`; консервативная проверка циклов.
- Запись через `&mut`: `*r := value`; runtime-ссылки на общие ячейки.
- Linear-записи/алиасы через аннотацию `let x: Ticket = ...`.
- 97 тестов; примеры `borrow_mut.kn`, `linear_record.kn`.

### M3c — Return refs + elided lifetimes (готово)

- Возврат ссылки разрешён только напрямую из ref-параметра.
- Возврат ссылки на локальное значение запрещён.
- Лексические заимствования удерживают источник до конца блока.
- 99 тестов; пример `return_ref.kn`.

### M3d — Explicit lifetimes + NLL-lite + File API (готово)

- Явные `'a` в сигнатурах; проверка соответствия lifetime возврата
  и ref-параметра.
- NLL-lite: временные заимствования заканчиваются после statement,
  сохранённые — живут до конца блока.
- Linear `File`: `open(path)`, `read(&file)`, `close(file)`.
- 109 тестов; примеры `return_ref.kn`, `file_api.kn`.

### M3e — NLL для сохранённых ссылок + File write (готово)

- NLL release после последнего использования сохранённой прямой ссылки;
  временные заимствования освобождаются после statement.
- `create(path)`, `write(&mut File, Str)`, `close(File)` с записью на диск.
- 114 тестов; примеры `nll.kn`, `file_write.kn`.
- Ограничения: циклы/лямбды/копии ссылок консервативны; borrow splitting нет.

### M3f — Field splitting + streaming (готово)

- Borrow splitting по полям верхнего уровня: независимые `&mut` на `r.x`/`r.y`.
- NLL-release для сохранённых полевых ссылок.
- File streaming: `read_line`, `read_bytes`, `seek`; запись append.
- 119 тестов; примеры `borrow_split.kn`, `file_stream.kn`.
- Ограничения: вложенные поля/списки/кортежи не splitting; NLL в циклах/лямбдах консервативен.

### M3g — NLL loops/copies/lambdas + nested splitting (готово)

- NLL по последнему использованию: циклы, копии ссылок, сохранённые лямбды.
- Вложенный borrow splitting: `r.a.b`, `r.inner.x`, `xs[0]`, `xs[1]`.
- Запись в текущую позицию файла.
- 127 тестов; пример `borrow_nested.kn`.
- Остаточное: сложный control-flow и утекающие замыкания консервативны;
  динамические индексы не splitting.

### M3h — Финальная полировка M3 (готово)

- Динамические индексы в borrow splitting: литеральный путь `[?]`
  консервативно конфликтует с любым индексом того же корня.
- Ссылки на символы строки: `&s[i]` и чтение `*r`; `&mut s[i]` запрещён
  из-за UTF-8.
- Linear: проверка утечек на `return`; потребление в
  `while true { ...; break }`; списки linear-значений.
- File: `write` перезаписывает с текущей позиции, `append` и `truncate`;
  проверки границ UTF-8 при перезаписи.
- 143 теста; примеры `borrow_dynamic.kn`, `linear_loop.kn`, `file_write_modes.kn`.
- Остаточное: замыкания с linear и произвольный control-flow.

### M4 — Нативный код

**M4a реализовано:** core IR (`pl-ir`) и lowering для Int/Bool/(),
функции/рекурсия/`let`/`:=`/`if`/`while`/`break`/`continue`, `println(Str)`
и `println(Int)`; Cranelift-кодогенерация, собственный ELF-линкер
(`PC32`/`PLT32`/`ABS32`/`ABS64`), `_start`/`write`/`exit` syscall-заглушки.
`pl build` даёт статический x86-64 ELF без libc и системного `ld`.

- 153 теста; примеры `native_hello.kn`, `native_arith.kn`.
- Ограничения на момент M4: аллокатор, списки/строки/записи и
  `match`/`for`; все целые — i64, суффиксы ширины игнорируются.
  Позже (M9) добавлены list/or-паттерны, пустые списки с типом,
  проверки переполнения/деления на ноль/сдвигов и диагностика
  интерполяции.

**M4b.1 реализовано:** `println(Bool)`, раздельные RX/RW `PT_LOAD`.

**M4b.2a реализовано:** bump-аллокатор в отдельном RW-сегменте (16 MiB),
`Str` как указатель на `{len, bytes}`, статические строки с заголовком,
`+`/`len`/`==`/`!=` и печать `Str`-переменных, runtime `write`/`alloc`.

**M4b.2b реализовано:** списки `[Int]`/`[Bool]`/`[Str]` как
`{len, data}`, литералы, `+`, индексация с runtime-bounds-check,
`len`, `for`.

**M4b.2c реализовано:** закрытые записи из скалярных полей как
heap-блоки с каноническим layout'ом (сортировка по имени), доступ
к полям, передача/возврат.

**M4b.2d реализовано:** мономорфные ADT как `{tag, payload}`, конструкторы,
`match` по вариантам/литералам/Bool/записям, guard'ы.

**M4b.2e реализовано:** `main(args: [Str])` через `__pl_entry`/`pl_args_list`,
`panic` (stderr + exit 101), нативные примеры ADT/string. M4b завершён.

**M4c.1 реализовано:** таблица секций (`.text/.data/.bss/.runtime/.heap/
.shstrtab`), `exit(code)`, native exit-код.

**M4c.2a реализовано:** `pl build --release` → Cranelift `opt_level=speed`.

**M4c.2b реализовано:** ARM64 ELF (Cranelift AArch64), отдельные
AArch64 syscall-заглушки (write/exit/alloc/print/str/list/args/panic),
`pl build --target aarch64`; тест под qemu-aarch64. 164 теста.

**M4 завершён.** Acceptance выполнен на x86-64 и ARM64: hello,
арифметика, списки, строки; ELF статический, есть LOAD-сегменты,
section headers и entry point. DWARF, envp/auxv, TLS и сигналы
добавлены в M10c/M10f.9; M2e, M5, M6, M7, M8 и M9 закрыты,
дальше — M10 (DWARF, native async/stdlib, модули, epoll).

- Acceptance: нативный hello world, арифметика, списки, строки; `ldd` пуст;
  `readelf` показывает корректные LOAD-сегменты и entry point.

### M5 — Логика (готово)

- AST/парсер: `rel`/`fact`/`table`, `solve`, `and`/`or`/`not`/`!`,
  `?var`, `is`; термы-атомы/числа/строки/списки/записи.
- Runtime: унификация + occurs check, DFS, cut, negation-as-failure,
  арифметика `is`, индекс клауз по первому аргументу.
- Табилизация: answer tables + наивный fixpoint; `ancestor` и
  grammar-парсер работают.
- Типы: параметры отношений, `solve` возвращает `List[Solution]`
  с полями `?var`; `each` обходит решения.
- 180 тестов; примеры `logic_ancestor.kn`, `logic_features.kn`,
  `logic_grammar.kn`.
- Acceptance: `ancestor`, грамматика парсера и Datalog-разбор выполнены.
- Полировка: SCC-level SLG suspension/restraint, `query` sugar, modules.

### M6 — Async + multicore (готово в интерпретаторе)

- **M6a реализовано:** `Task`, `spawn`, `await`, `async fn`, пул
  воркеров, `sleep(ms)`, `skn run --threads N`, линейный `Task`,
  Send-проверки.
- **M6b реализовано:** `Chan[T]` (`chan`/`send`/`recv`),
  `Mutex`/`RwLock`/`Shared` (`mutex_get`/`mutex_set`/`mutex_update`,
  `rw_read`/`rw_write`, `shared_get`).
- **M6-polish реализовано:** work-stealing (per-worker deque + steal),
  TCP echo API (`tcp_listen`/`tcp_accept`/`tcp_read`/`tcp_read_line`/
  `tcp_write`/`tcp_close`/`tcp_local_addr`).
- Параллельные CPU-задачи реально выполняются воркерами; echo-сервер
  проверен Rust-тестом с реальным TCP-клиентом.
- Остаточное: stackless-корутины с миграцией внутри await, epoll/
  nonblocking, отмена задач, blocking pool, native async/Task.
- 189 тестов; примеры `async_tasks.kn`, `async_parallel.kn`,
  `async_channel.kn`, `shared_state.kn`, `network/echo_server.kn`.

### M7 — Stdlib и демо (готово в интерпретаторе)

- **fs:** `read_file`/`write_file`/`read_file_bytes`/`write_file_bytes`/
  `file_exists`.
- **bytes:** `Bytes`, `bytes_len`/`bytes_get`/`bytes_slice`/`bytes_concat`/
  `bytes_patch`/`bytes_to_str`/`str_bytes`, `read_u32_le`/`write_u32_le`/
  `read_u64_le`/`write_u64_le`.
- **elf:** `elf_is_valid`/`elf_section_exists`/`elf_section_offset`/
  `elf_section_size`/`elf_section_addr` для ELF64 little-endian.
- **text:** `chars`/`trim`/`split`/`split_whitespace`/`starts_with`/
  `ends_with`/`replace`/`slice`/`parse_int`/`parse_float`.
- **fmt:** `fmt_hex`/`fmt_bin`/`fmt_fixed`.
- Демо: `examples/calculator.kn` (рекурсивный спуск по `[Char]`) и
  `examples/elf_patch.kn` (bounds-checked патч копии секции).
- Type checker: аффинный `Bytes`, read-only параметры `&Str`/`&Bytes`,
  временные ссылки на литералы и результаты вызовов.
- 197 тестов; документированные ограничения — только интерпретатор,
  нет in-place/mmap, ELF64 little-endian и таблица секций.
- Acceptance: безопасный патч файла, калькулятор, тесты, документация.

### M8 — Release polish (готово)

- **ELF-символы:** `.symtab`/`.strtab` с именами функций; `nm` и
  `readelf -s` видят `main`, `__pl_entry` и data-объекты.
- **Backtrace интерпретатора:** `RuntimeError` несёт call stack
  `TraceFrame { function, span }`; CLI печатает `call stack:` с
  файлом/строкой/колонкой.
- **Диагностики:** подсветка всего span (а не одного символа),
  корректный gutter и табы; подсказки ближайших имён и типов
  (`pritnln` -> `println`, `Innt` -> `Int`); стабильные коды
  `PL0001/PL0002/PL0100/PL0101/PL0103/PL0200/PL0300/PL0301`.
  `pl check`/`pl build`/`skn run --check` собирают несколько
  независимых ошибок: parser восстанавливается на следующем
  объявлении, type checker — на следующей функции.
- **CLI:** `pl --version` / `pl version`, `docs/release.md`.
- ARM64 и `--release` (Cranelift opt_level=speed) закрыты в M4.
- 202 теста на момент M8; acceptance: release checklist, символы,
  backtrace интерпретатора и диагностики проверены тестами.
- На момент M8 оставалось: DWARF/line tables, native backtrace,
  native async/stdlib, модульная видимость, epoll.

### M9 — Native debug (готово)

- **Shadow stack:** runtime-глобалы `TRACE_DEPTH`/`TRACE_STACK` на 4096
  кадров; `pl_trace_enter(Str*)`/`pl_trace_leave()` на x86-64 и ARM64.
- **Инструментация:** codegen вставляет enter в пролог каждой PL-функции
  и leave перед `return`; panic-заглушка печатает имена из shadow stack.
- **Source-имена:** `pl build` передаёт в codegen `trace_names` вида
  `inner (file.kn:1:1)`, поэтому native panic показывает файл/строку.
- `nm`/`readelf -s` по-прежнему видят символы функций.
- 206 тестов на момент M9; после аудита — 217, после M10a–f.54 — 313.
- Остаточное на момент M9: DWARF line tables, native async/stdlib/логика,
  модульная видимость, epoll/nonblocking и отмена задач.

### M10 — Modules, async I/O и DWARF

**M10a (готово): модульная видимость функций, типов, типажей и вариантов.**
- `mod`/`use`/`pub` для функций, типов, типажей и вариантов: private доступны внутри модуля,
  `pub` — по qualified-пути, `use name`/`use *` дают alias/импорт.
- `skn run` по умолчанию делает type check, `--no-check` отключает.

**M10b (готово): отмена и nonblocking TCP.**
- `cancel(task)` ставит cooperative-флаг и join'ит задачу; проверки
  в блоках, циклах и `sleep`.
- `tcp_listener_nonblocking`/`tcp_stream_nonblocking`,
  `tcp_accept_opt`/`tcp_read_opt`; `WouldBlock` -> `None`.

**M10c (готово): DWARF v4 line info.**
- `gimli` + `DebugFunction`; `.debug_info/.debug_abbrev/.debug_line/
  .debug_line_str/.debug_str`; `addr2line`/`readelf` работают.
- Размечаются начала функций, не каждая инструкция.

**M10e (готово): native Char и Str-интерполяция.**
- `Type::Char`/`ElemType::Char`, Char в match/list, UTF-8 `println`.
- Str/Int/Bool/Char/Float/Bytes-интерполяция `{name}`/`{{`/`}}`; Int-format specs (`x`/`X`/`b`/`o`).

**M10f (готово):**
- native lowering logic/ELF; async снижен последовательно (f.11);
- epoll reactor с eventfd сделан (f.13); blocking pool сделан (f.20);
  native TCP получил общий epoll reactor/eventfd (f.36, f.45);
- envp/auxv/TLS/сигналы сделаны (f.9);
- suspension негрунтовых подцелей (delta-fixpoint уже есть, f.14);
- blocking pool.
- 313 тестов после M10a–f.54 (modules, Char/Float/Bytes/fs/env, logic/parallel async/Unicode text/ELF, pipelines/Option/Result/tuples/file handles, nested/recursive generic ADTs/functions, traits, modules, open records, stack effects, TCP/Chan/Shared/Mutex, print, shared heap, references/borrowing, aggregate show/str, arena chunk recycling, native Drop/free-list, shallow-free list containers, shared-arena copy-out/free, conservative handle Drop, native TCP epoll cancellation, handle refcount for function arguments/returns, full aggregate/container/spawn ownership, boxed-local Drop, list/text temporary ownership, owned temporary refs, non-ground logic answers, grammar/linker docs, owned aggregate/return refs, borrowed pipelines, answer subsumption/compaction, allocator magazine/coalescing, shared epoll reactor/eventfd, SLG answer restraint/suspension, multi-error diagnostics/error codes, @send/@sync, function pointers, namespace aliases, top-down positive SLG, multi-error statements, non-capturing native lambdas, release man/GPG, clone/borrow builtins, base64/hexdump examples, stdin bytes, Termux host-default target, Skein/skn naming and .kn sources).

---

## 11. Примеры

### 11.1 Hello

```text
fn main() {
  println("hello, pl")
}
```

### 11.2 CLI: CRC файла

```text
fn main(args: [Str]) -> Result[(), Error] {
  let path = args.require(1)?
  let data = fs::read(path)?

  let crc = data
    | chunks(4)
    | map \le_u32
    | fold(0, \xor)

  println("crc = {crc:08x}")
  Ok(())
}
```

### 11.3 Парсер выражений

```text
type Token = Num(Int) | Plus | Minus | Eof
type Expr = Num(Int) | Add(Expr, Expr) | Sub(Expr, Expr)

fn parse_expr(tokens: &[Token]) -> Result[Expr, ParseError] {
  match tokens {
    [Num(n), ..rest] => parse_term(n, rest)
    _ => Err(ParseError::Unexpected)
  }
}

fn parse_term(lhs: Int, tokens: &[Token]) -> Result[Expr, ParseError] {
  match tokens {
    [Plus, Num(n), ..rest] => parse_term(lhs + n, rest)
    [Minus, Num(n), ..rest] => parse_term(lhs - n, rest)
    [Eof] => Ok(Expr::Num(lhs))
    _ => Err(ParseError::Unexpected)
  }
}
```

### 11.4 Логика: предки

```text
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
```

### 11.5 Патчинг ELF

```text
fn patch_section(
  data: &Bytes,
  out: Str,
  section: &Str,
  offset: Int,
  replacement: Bytes,
) -> Bool {
  if not elf_is_valid(data) { return false }
  if offset < 0 { return false }

  let size = elf_section_size(data, section)
  if offset + bytes_len(&replacement) > size { return false }

  let start = elf_section_offset(data, section)
  write_file_bytes(out, bytes_patch(data, start + offset, replacement))
  true
}
```

Патчится копия файла: исходный ELF не меняется, границы секции
проверяются до записи. Program headers и релокации пока не трогаются.

### 11.6 Async

```text
fn main() {
  let t = spawn {
    sleep(1000)
    println("tick")
  }
  await t
}
```

---

## 12. Решения и открытые вопросы

### Решено

- **Имя** — PL/`pl` временно; переименуем один раз позже.
- **ADT + match** — базовая основа языка.
- **Типажи** — встроенные (`Eq`, `Ord`, `Show`, `Add`, ...) и
  пользовательские `trait`/`impl` с одним параметром и concrete impl'ами.
- **Числа** — фиксированные ширины `i8..i64`/`u8..u64`/`f64`, суффиксы
  (`42u8`, `1.5f64`), по умолчанию `i64`/`f64`.
- **Строки** — UTF-8, байтовый индекс, итерация по `Char`; графемы позже.
- **Логика** — A+ гибрид, cut и табилизация входят в v1.
- **Пакеты** — локальные path-зависимости; registry позже.
- **Паника** — abort без размотки.
- **Async** — stackless (state machine), запрет заимствований через `await`.
- **Multicore** — work-stealing executor сразу в v1; N воркеров авто по CPU
  или `--threads N`.
- **Send/Sync** — явные маркерные атрибуты `@send`/`@sync`, компилятор
  проверяет поля; авто-вывода нет, сигнатуры используют `T: Send`/`T: Sync`.
- **Общее состояние** — `Mutex`, `RwLock`, `Chan`, `Shared`; сырые атомики
  только внутри stdlib.
- **Блокирующие syscalls** в async-задачах запрещены.
- **Линейность** — аффинные по умолчанию + `linear` opt-in.
- **Записи** — структурные.
- **Линковка** — собственный минимальный ELF-линкер, без системного `ld`.

### Осталось

1. **`@send`/`@sync` для обобщённых типов.** Как выражать условные
   реализации: `@send type Box[T]` требует `T: Send`? Нужны ли
   отрицательные пометки (`@not_send`) для типов с указателями/потоками.
2. **Формат `pl.toml`** и path-зависимостей.
3. **`Chan`:** bounded/unbounded, backpressure, `select`.
4. **Отмена задач** — v1 или v2.
5. **Big numbers и графемы** — осознанно позже.
6. **Паника в потоках** — `exit_group` сразу или сначала dump всех стеков.

---

## 13. Что дальше

- [x] **M1:** tree-walking интерпретатор, `hello.kn` и `pipeline.kn`.
- [x] **M1.5:** `for`/`while`, ADT-конструкторы, `Result`/`Option` + `?`.
- [x] **M2a:** numeric suffixes, HM-вывод, ADT/записи/алиасы, `pl check`.
- [x] **M2b:** generic-функции, встроенные trait-границы, солвер границ.
- [x] **M2c:** открытые записи с row-переменными, исчерпывающность `match`.
- [x] **M2d:** пользовательские `trait`/`impl`, trait-границы, диспетчеризация.
- [x] **M2e:** row-полиморфные стек-эффекты, generic `impl`, default-методы,
  перегрузка sum/abs/int/float.
- [x] **M2e-polish:** видимость `mod`/`use` (M10d); namespaces — qualified-имена без runtime-объектов.
- [x] **M3a:** move, `&`/`&mut`/`*`, linear ADT, базовый borrow checker.
- [x] **M3b:** мерж веток, запись через `&mut`, linear-записи.
- [x] **M3c:** возврат ссылок из ref-параметров, elided lifetimes.
- [x] **M3d:** явные `'a`, NLL-lite, linear File API.
- [x] **M3e:** NLL для сохранённых ссылок, File write/close.
- [x] **M3f:** borrow splitting по полям, NLL полевых ссылок, file streaming.
- [x] **M3g:** NLL в циклах/копиях/лямбдах, вложенный splitting, write в позицию.
- [x] **M3h:** динамические индексы/строки, linear-циклы и `return`, append/truncate.
- [x] **M4a:** core IR, Cranelift, syscall-рантайм, ELF-линкер, hello/arith.
- [x] **M4b.1:** `println(Bool)`, раздельные RX/RW-сегменты.
- [x] **M4b.2a:** bump-аллокатор, `Str`, concat/len/eq, dynamic println.
- [x] **M4b.2b:** списки `[Int]`/`[Bool]`/`[Str]`, индексация, `len`, `for`.
- [x] **M4b.2c:** закрытые записи, layout полей, доступ/передача/возврат.
- [x] **M4b.2d:** мономорфные ADT, конструкторы, `match`, guards.
- [x] **M4b.2e:** аргументы `main`, `panic`, нативные ADT/string примеры.
- [x] **M4c.1:** section headers, `exit(code)`, native exit-код.
- [x] **M4c.2a:** `pl build --release`, Cranelift opt_level=speed.
- [x] **M4c.2b:** ARM64 ELF, AArch64 runtime-заглушки, qemu-тест.
- [x] **M4:** acceptance достигнут на x86-64 и ARM64.
- [x] **M4-polish/DWARF:** line info для native (M10c).
- [x] **M10f.9:** envp/auxv, TLS, сигналы.
- [x] **M5:** логика с cut, typed solutions, индексированием и таблизацией.
- [x] **M5-polish:** негрунтовые answer tables, `query` sugar, modules; answer subsumption/restraint и SCC-level suspension.
- [x] **M6a:** spawn/await, async fn, пул воркеров, --threads N, sleep.
- [x] **M6b:** Chan/Mutex/RwLock/Shared между задачами.
- [x] **M6-polish:** work-stealing, TCP echo-сервер.
- [x] **M6-runtime-polish:** nonblocking TCP и отмена задач (M10b).
- [x] **M6-runtime-polish:** epoll-реактор, native async, blocking pool, native TCP epoll-wait.
- [x] **M7:** fs/bytes/ELF/text/fmt stdlib, калькулятор и безопасный ELF-патчер.
- [x] **M8:** release-polish — symtab, backtrace, диагностики, `pl --version`.
- [x] **M9:** native backtrace через shadow stack, source-имена кадров.
- [x] **M10a:** модульная видимость функций, типов, типажей и вариантов (`mod`/`use`/`pub`).
- [x] **M10b:** отмена задач и nonblocking TCP.
- [x] **M10c:** DWARF v4 line info для native.
- [x] **M10d:** полная видимость модулей: функции, типы, варианты, типажи.
- [x] **M10e:** native Char/UTF-8 и Str-интерполяция.
- [x] **M10f.1:** native Int-интерполяция.
- [x] **M10f.2:** native Bool/Char-интерполяция.
- [x] **M10f.3:** native nested ADT/records и списки ADT.
- [x] **M10f.4:** native Float, Float-контейнеры и Float-интерполяция.
- [x] **M10f.5:** native Int-format specs (`x`/`X`/`b`/`o`, zero-padding).
- [x] **M10f.6:** native Bytes, печать/интерполяция и контейнеры.
- [x] **M10f.7:** native fs (`read_file*`/`write_file*`/`file_exists`).
- [x] **M10f.8:** epoll-wait и отмена blocking TCP.
- [x] **M10f.9:** envp/auxv, статический TLS и фатальные сигналы.
- [x] **M10f.10:** стратификация таблиц и отложенная негация.
- [x] **M10f.11:** native последовательный async, sleep/cancel, assert/fmt.
- [x] **M10f.12:** native text builtins.
- [x] **M10f.13:** постоянный epoll reactor с eventfd.
- [x] **M10f.14:** SLG-подобная дельта-таблицация со стратификацией.
- [x] **M10f.15:** native endian-операции и ELF magic.
- [x] **M10f.16:** native ELF-секции (`elf_section_*`).
- [x] **M10f.17:** native text remainder.
- [x] **M10f.18:** native logic (`solve` → `[record]`).
- [x] **M10f.19:** параллельный native async (fork+pipe).
- [x] **M10f.20:** blocking pool и отмена fs.
- [x] **M10f.21:** SLG-подобные suspension/resume тесты.
- [x] **M10f.22:** non-ground not, structured spawn fallback, Unicode text.
- [x] **M10f.23:** native stdlib, pipelines/lambdas, Option/Result/?, tuples.
- [x] **M10f.24:** native file handles.
- [x] **M10f.25:** native nested lists and generic ADTs.
- [x] **M10f.26:** native TCP, Chan/Shared/Mutex, type_of shapes.
- [x] **M10f.27:** native print, recursive generics, shared heap, float trim.
- [x] **M10f.28:** native references and borrowing.
- [x] **M10f.29:** native generics, traits, modules, open records, stack effects.
- [x] **M10f.30:** aggregate show/str, refs in aggregates, return-only generics.
- [x] **M10f.31:** shared-arena chunk free-list and deep-copy.
- [x] **M10f.32:** native Drop and allocator free-list.
- [x] **M10f.33:** shallow-free list containers in copy-retaining builtins.
- [x] **M10f.34:** shared-arena free-list and copy-out.
- [x] **M10f.35:** conservative handle Drop with escape analysis.
- [x] **M10f.36:** native TCP epoll-wait and cooperative cancellation.
- [x] **M10f.37:** refcounted handle arguments for user functions.
- [x] **M10f.38:** refcounted handle returns with escape clone.
- [x] **M10f.39:** full native ownership: aggregates, containers, spawn, list builtins, boxed locals and text temporaries.
- [x] **M10f.40:** owned temporary refs and native fs-cancellation coverage.
- [x] **M10f.41:** non-ground logic answer tables, grammar and linker documentation.
- [x] **M10f.42:** owned immutable refs in aggregates and returns.
- [x] **M10f.43:** borrowed mutable refs, borrowed list pipelines and logic answer subsumption.
- [x] **M10f.44:** logic table compaction after fixpoint.
- [x] **M10f.45:** per-task allocator magazine, sorted coalescing free-lists and shared epoll reactor with eventfd cancellation.
- [x] **M10f.46:** incremental SLG answer restraint and SCC-level suspension/resumption coverage.
- [x] **M10f.47:** multi-error parser/type-checker diagnostics and stable error codes.
- [x] **M10f.48:** `@send`/`@sync` attributes, function types/pointers and namespace aliases.
- [x] **M10f.49:** top-down positive SLG, statement-level multi-error, generic `@send`/`@sync`, non-capturing native lambdas and release man/GPG polish.
- [x] **M10f.50:** `clone` builtin, borrowing builtins/comparisons, owned-return/bytes-view native fixes and base64 example.
- [x] **M10f.51:** hexdump example with offsets, hex groups, ASCII column and padding.
- [x] **M10f.52:** `read_stdin_bytes` builtin and file/stdin hexdump without hardcoded demo data.
- [x] **M10f.53:** host-architecture default for `pl build` and Termux/ARM64 docs.
- [x] **M10f.54:** Skein naming, `skn` CLI, `.kn` source extension and renamed examples.
- [x] **M10f завершён**; структурированный fork-spawn использует глобальную shared mmap-арену; остаточные ограничения — освобождение чанков и Unicode-регистр text.
- [x] **Грамматика:** `docs/grammar.md`, golden AST и разбор всех `examples/*.kn`.
- [x] **Multicore-дизайн:** `@send`/`@sync`, `Mutex`/`Chan`, `clone`/futex,
  work-stealing и реактор — спецификация и реализация M6.
- [x] **Линкер:** `docs/linker.md` — object-файлы Cranelift, таблицы символов, релокации и layout сегментов.

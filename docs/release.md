# Skein — release, packaging и установка

Текущая версия: **0.1.0**. Это первый публичный срез Skein: статически
типизированный язык с интерпретатором и нативным x86-64/ARM64
бэкендом, а не production-runtime.

## Версионирование

- SemVer: `MAJOR.MINOR.PATCH`.
- До `1.0` минорные версии (`0.x`) могут содержать несовместимые
  изменения языка/stdlib; они перечисляются в `changelog.md`.
- Патч-версии — исправления без намеренных breaking changes.
- Версия задаётся в `Cargo.toml` (`[workspace.package] version`) и
  печатается `skn --version` вместе с коротким git-коммитом и профилем:
  `skn 0.1.0 (38f0d1a, release)`. Это помогает заметить устаревший
  бинарь.
- Релизный тег: `vX.Y.Z`.

## Артефакты

`scripts/package.sh` собирает host-релиз:

```text
dist/
  skein-0.1.0-x86_64-unknown-linux-gnu/
    bin/skn
    LICENSE-APACHE
    LICENSE-MIT
    README.md
    changelog.md
    SHA256SUMS
    share/doc/skein/*.md
    share/examples/skein/examples/*.kn
    share/man/man1/skn.1
  skein-0.1.0-x86_64-unknown-linux-gnu.tar.gz
  skein-0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256
```

Тарбол детерминирован настолько, насколько позволяет toolchain:
сортировка файлов, `--mtime` из последнего git-коммита, owner/group 0.
Бинарник strip'ится, если доступен `strip`. Публикуется SHA-256;
если задан `SKEIN_GPG_KEY`, `package.sh` дополнительно делает
detached ASCII-armored подпись `*.tar.gz.asc`.

## Сборка из исходников

```sh
cargo build --release --locked -p pl-cli
./target/release/skn --version
```

Требования: Rust 1.85+, Linux x86-64 или ARM64. Для ARM64-сборки нужен
aarch64-toolchain/Cranelift target; `skn build --target aarch64`
собирает ARM64 ELF, но сам CLI остаётся host-бинарником. По умолчанию
`skn build` выбирает архитектуру хоста (x86-64 или ARM64).

## Установка

Из исходников:

```sh
./scripts/install.sh
# или
PREFIX=/usr/local sudo ./scripts/install.sh
```

По умолчанию ставит в `~/.local`:

```text
$PREFIX/bin/skn
$PREFIX/share/doc/skein/*.md
```

Флаги: `--prefix DIR`, `--skip-build`, `--uninstall`.
Устанавливается и man-страница `share/man/man1/skn.1`.

### Termux / ARM64

Кросс-компиляция программы с x86-64 хоста:

```sh
skn build examples/base64.kn --target aarch64 -o base64-arm64
# скопировать base64-arm64 на телефон и запустить
```

Сборка самого компилятора на Termux:

```sh
pkg install rust clang
cargo build --release --locked -p pl-cli
./target/release/skn build examples/base64.kn -o base64-arm64
./base64-arm64 "Hello"
```

`skn build` без `--target` на ARM64-хосте собирает ARM64 ELF.

Из тарбола:

```sh
tar -xzf skein-0.1.0-x86_64-unknown-linux-gnu.tar.gz
sudo install -m755 skein-0.1.0-x86_64-unknown-linux-gnu/bin/skn /usr/local/bin/skn
sudo cp -R skein-0.1.0-x86_64-unknown-linux-gnu/share/doc/skein /usr/local/share/doc/
```

Проверка checksum:

```sh
sha256sum -c skein-0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256
```

## Пакетирование

```sh
./scripts/package.sh              # собрать release и упаковать
./scripts/package.sh --skip-build # упаковать готовый target/release/skn
make package
```

Артефакты кладутся в `dist/` (игнорируется git).

## Проверка перед релизом

```sh
./scripts/verify.sh
# или
make verify
```

`verify.sh` выполняет:

- `cargo fmt --all -- --check`;
- `cargo clippy --all-targets -- -D warnings`;
- `cargo test`;
- `skn check`/`skn run` для всех `examples/*.kn`;
- native build/run всех примеров на x86-64 и, если доступен
  `qemu-aarch64-static`, на ARM64;
- release-сборка `cargo build --release --locked -p pl-cli` и smoke
  `target/release/skn run`/`build` на `base64.kn` (x86-64 и ARM64).

Текущий gate: **313 тестов**, clippy чист, все примеры native
x86-64/ARM64 проходят.

## Что входит в 0.1.0

- Лексер, парсер, AST, диагностики с file:line:column и span.
- HM-вывод типов, ADT, записи, trait/impl, generic, stack effects.
- Move/borrow/NLL, линейные типы, `&`/`&mut`, owned refs.
- Интерпретатор: пайплайны, `spawn`/`await`, `async fn`, `Chan`,
  `Mutex`/`RwLock`/`Shared`, логика с cut/таблизацией.
- Stdlib интерпретатора: fs/bytes/ELF/text/fmt.
- Нативный бэкенд: Cranelift, собственный ELF-линкер, x86-64 и ARM64,
  `.text/.data/.bss/.runtime/.heap/.symtab/.strtab`.
- Native backtrace, DWARF v4 line info, ELF-символы.
- Native ownership: Drop/free-list, shared arena, handle refcount,
  агрегаты/контейнеры/`spawn`, boxed locals, owned refs.
- TCP с epoll-wait и отменой; nonblocking TCP.
- Логика: негрунтовые answer-таблицы, answer subsumption/compaction.
- Грамматика: `docs/grammar.md`; линкер: `docs/linker.md`.

## Известные ограничения 0.1.0

- Native-бэкенд поддерживает не весь язык; логика вычисляется
  статически, ELF-патчинг — через stdlib-копию.
- UTF-8: индексация строк по байтам, `Char` — по code point; нет
  графемных кластеров и `&mut` на индекс строки.
- Allocator: per-process heap 16 MiB, shared arena 64 MiB; нет
  per-thread кэшей/compaction.
- ELF stdlib: только ELF64 little-endian и таблица секций; нет
  program headers/релокаций в API.
- TCP API блокирующий (есть nonblocking-примитивы); fs-отмена через
  SIGTERM после grace, не кооперативная.
- Diagnostics: multi-error по независимым объявлениям/функциям и statement-уровню внутри функции; стабильные коды `PL0001/PL0002/PL0100/PL0101/PL0103/PL0105/PL0106/PL0107/PL0200/PL0300/PL0301`.
- Модули: `mod`/`use`/`pub`, групповые импорты/алиасы и qualified-имена;
  runtime-объектов модулей нет.
- `@send`/`@sync` проверяют функции и типы; для generic-типов
  генерируется условный маркерный impl.
- Function-типы `fn(T) -> R`: именованные function pointers и
  non-capturing lambdas в native; capturing closures не поддержаны.
- Нет package manager/`pl.toml`, REPL и LSP.

## Чек-лист релиза

1. Обновить версию в `Cargo.toml`.
2. Обновить `changelog.md`, `docs/m10-log.md`, `docs/release.md`.
3. `./scripts/verify.sh`.
4. `./scripts/package.sh`.
5. Проверить `tar -tzf`, `sha256sum -c`, `skn --version`, установку в
   временный `PREFIX`.
6. Commit, tag `vX.Y.Z`.
7. Опубликовать tar.gz + `.sha256` (и исходники).

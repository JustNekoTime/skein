# Skein projects

A Skein project is a directory containing a `skein.skn` manifest. The
manifest describes the project name, entry file, version, and output
directory. Project commands work from any subdirectory: `skn` walks up to the
nearest `skein.skn`.

## Quick start

```sh
skn init hello
cd hello
skn build run
```

`skn new` is an alias for `skn init`. It writes:

```text
hello/
  skein.skn
  src/main.kn
  .gitignore
```

Build and run the native binary:

```sh
skn build
./out/bin/hello
```

Run without building (interpreter):

```sh
skn run
```

Pass arguments to the program:

```sh
skn build run -- one two
skn run -- one two
```

## Commands

| Command | What it does |
|---|---|
| `skn init [name]` | Create a project in `name/`, or in the current directory when no name is given |
| `skn build` | Build the project binary into `out/bin/<name>` |
| `skn build install` | Same as `skn build` |
| `skn build run [-- args...]` | Build, then execute the binary from the project root |
| `skn build check [--effects] [--short\|--json] [--quiet]` | Type-check the project entry |
| `skn build clean` | Remove `out/` and `.skein-cache/` |
| `skn clean` | Same as `skn build clean` |
| `skn run [-- args...]` | Run the entry file in the interpreter |
| `skn check [--effects] [--short\|--json] [--quiet]` | Type-check the entry file |
| `skn doc [builtin]` | Print builtin signatures (`skn stdlib` is an alias) |

`skn build --help` prints the project steps and options.

Build options:

- `--release` — enable Cranelift speed optimization.
- `--target x86_64|aarch64` — choose the output architecture.
- `-o, --output <path>` — override the output executable path.
- `--effects` — print stack effects with `build check`.
- `--short` — one-line diagnostics with `build check`.
- `--json` — compact machine-readable JSON on stdout with `build check`.
- `-q, --quiet` — suppress `build ok` / `check ok` success output.

`skn check --short` prints one line per error as
`path:line:column: SKNxxxx: message`; `--json` prints a single compact JSON
object (`ok`, `path`, `diagnostics`, `functions`) on stdout. Human diagnostics
remain the default.

`build run` refuses to execute a cross-compiled binary. Build it with
`--target` and copy it to the target machine.

## Manifest

`skein.skn` is a single Skein record literal. It is parsed by the normal
Skein lexer and parser, so it supports comments, trailing commas, and the same
string syntax as source files.

```skein
# Skein project manifest.
%{
  name: "hello",
  version: "0.1.0",
  entry: "src/main.kn",
  output: "out",
  description: "A new Skein project",
}
```

### Fields

| Field | Required | Default | Meaning |
|---|---|---|---|
| `name` | yes | — | Project and executable name. ASCII letters, digits, `-`, `_`; at most 64 bytes |
| `version` | no | `0.1.0` | Project version string |
| `entry` | no | `src/main.kn` | Entry source file, relative to the project root |
| `output` | no | `out` | Build output directory, relative to the project root; must not be `.` |
| `description` | no | — | Human-readable description |

`entry` and `output` must be relative paths that stay inside the project
directory. Duplicate or unknown fields are errors. Manifest diagnostics use
the stable code `SKN0400` and include a source span:

```text
error[SKN0400]: `entry` must be a string
 --> skein.skn:3:10
   |
 3 |   entry: 42,
   |          ^^
```

The manifest is deliberately data-only for now. A future `build.kn` can add
custom build steps and a real build graph.

## Build output

The default layout is:

```text
hello/
  skein.skn
  src/main.kn
  out/
    bin/hello
  .skein-cache/     # reserved for future incremental builds
```

`out/` and `.skein-cache/` are generated; the generated `.gitignore` in a new
project ignores them.

A custom output directory is supported:

```skein
%{
  name: "hello",
  output: "build",
}
```

This produces `build/bin/hello`.

## Cross-compilation

The manifest does not pin a target; pass it on the command line:

```sh
skn build --target aarch64
```

The result is a static ARM64 ELF. The compiler itself stays a host binary.
On an ARM64 host, the default target is ARM64; on x86-64 it is x86-64.

## Project discovery

`skn` searches the current directory and each parent for `skein.skn`. The
nearest manifest wins. This means `skn build` works from `src/`, `src/nested/`,
or anywhere else inside the project.

If no manifest is found, commands that require a project print:

```text
error: no `skein.skn` found in this directory or its parents
hint: run `skn init` to create a project
```

File mode is still available: `skn build path/to/file.kn`,
`skn run path/to/file.kn`, and `skn check path/to/file.kn` do not require a
project.

## Design notes: what we borrowed from Zig

Zig's project experience was the main reference. In particular:

- `zig init` scaffolds a project with a build script and a manifest.
- `zig build` runs a default install step; named steps such as
  `zig build run` and `zig build test` are explicit.
- `zig build --help` lists steps and options in the project.
- `build.zig.zon` is a data manifest for package metadata, dependencies, and
  package paths.
- `build.zig` is a Zig program that constructs a build graph with
  `std.Build`, enabling parallelism and caching.
- Cross-compilation is a first-class command-line option.

Skein's first project slice keeps the parts that matter most for a small
language:

- a project root and a manifest file;
- `skn init` scaffolding;
- `build`, `build run`, `build check`, and `clean` steps;
- `build --help` with project-aware output;
- `--release` and `--target` options;
- a predictable `out/bin/<name>` install layout.

The manifest is a Skein record rather than a separate configuration language,
so `.skn` files use the same syntax as the language. This mirrors Zig's use of
ZON for `build.zig.zon`.

## Future work

- `build.kn`: a real build script for custom steps, generated files, and
  command pipelines.
- A build graph with dependency ordering, parallelism, and incremental caching.
- Dependencies with content hashes and a lock file.
- `skn add` / `skn remove` for package management.
- `skn test` and a test runner.
- Workspaces and multiple targets per project.
- Install prefixes and `skn install`.
- Richer manifest metadata (authors, license, repository, keywords).

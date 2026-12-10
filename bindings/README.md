# Darl bindings

These packages let applications in other languages load a configuration, check it against its Darl schema, and read it as native data with defaults filled in. Every binding calls the same Rust code as the `darl` command, so each language checks exactly as `darl check-config` does and reports the same diagnostics.

| Language           | Calls Darl through            | Load a file                       |
|--------------------|-------------------------------|-----------------------------------|
| [C, C++][c]        | `libdarl`                     | `darl_load(request)`              |
| [C#][csharp]       | `libdarl`, with P/Invoke      | `Darl.LoadFile("app.toml")`       |
| [D][d]             | `libdarl`, with `extern(C)`   | `loadFile("app.toml")`            |
| [Dart][dart]       | `libdarl`, with dart:ffi      | `darl.loadFile("app.toml")`       |
| [Elixir][elixir]   | a Rustler NIF                 | `Darl.load_file("app.toml")`      |
| [Go][go]           | `libdarl`, with cgo           | `darl.LoadFile("app.toml", &cfg)` |
| [Haskell][haskell] | `libdarl`, with the FFI       | `loadFile defaultOptions path`    |
| [Java][java]       | `libdarl`, with FFM           | `Darl.loadFile(path, options)`    |
| [JavaScript][js]   | WebAssembly                   | `darl.loadFile("app.toml")`       |
| [Julia][julia]     | `libdarl`, with ccall         | `Darl.load_file("app.toml")`      |
| [Lua][lua]         | `libdarl`, with a C module    | `darl.load_file("app.toml")`      |
| [Nim][nim]         | `libdarl`, with std/dynlib    | `loadFile("app.toml")`            |
| [OCaml][ocaml]     | `libdarl`, with C stubs       | `Darl.load_file "app.toml"`       |
| [Perl][perl]       | `libdarl`, with FFI::Platypus | `Darl::load_file("app.toml")`     |
| [PHP][php]         | `libdarl`, with FFI           | `Darl::loadFile("app.toml")`      |
| [Python][python]   | a native module               | `darl.load("app.toml")`           |
| [R][r]             | `libdarl`, with .Call         | `darl_load_file("app.toml")`      |
| [Ruby][ruby]       | `libdarl`, with Fiddle        | `Darl.load_file("app.toml")`      |
| [Swift][swift]     | `libdarl`, directly           | `Darl.loadFile("app.toml")`       |
| [Zig][zig]         | `libdarl`, with translate-c   | `darl.loadFile(gpa, path, .{})`   |

Each binding also loads a configuration held as text, takes a schema as a path or as text, fills `${NAME}` holes from bindings you pass, and raises or returns an error holding every diagnostic, each with its code, message, file, line, and column. Each folder's README shows how to install and use that binding.

## The request and the result

Every binding sends one JSON request and decodes one JSON result, so a binding for another language needs only `darl_load` and a JSON library.

The request is an object:

- `config`: `{"path": "app.toml"}`, or `{"text": "...", "format": "toml", "name": "app.toml"}`.
- `schema`, optional: `{"path": "app.schema.darl"}`, or `{"text": "...", "name": "app.schema.darl"}`.
- `bindings`, optional: hole names to strings, numbers, booleans, or `null`; a string stays a string.
- `env`, optional: `true` reads the environment variables the schema claims with `@env` and `env_prefix`.
- `template`, optional: `true` reads `${...}` in JSON, TOML, YAML, and KDL strings as holes.
- `protocol`, optional: `1`, the version every binding reads now.

A text configuration's `format` is `darl`, `json`, `toml`, `yaml`, or `kdl`; by default, the one its `name`'s extension names, else Darl. Without `schema`, the configuration's `#:schema` line or its own types are the schema.

The result is one of:

```json
{"ok": true, "value": {"port": 80, "mode": "safe"}, "warnings": []}
{"ok": false, "error": "error[DRL2001 constraint-violated]: ...", "diagnostics": [...]}
```

`value` is the configuration as `darl export` writes it: defaults filled in, and typed values such as `30s` or `10.0.0.1` as their canonical strings. Each diagnostic has the shape `darl check-config --format json` prints: `severity`, `code`, `name`, `message`, `notes`, and `labels`, each label with `file`, `line`, `column`, `end_line`, `end_column`, and `message`. A configuration is refused when it has an error, when a constraint still waits for an unbound hole, or when it is a YAML stream of several documents.

## Building and testing

`make bindings` builds the C library, the Python wheel, and the WebAssembly package; `make bindings-test` runs every binding's tests. They need a C compiler, Go, Ruby, Python with `maturin`, Node.js, Bun, Deno, Java 22 or later with Maven, the .NET 8 or later SDK, Swift, OCaml with dune and yojson, GHC with cabal, DMD with dub, Perl with FFI::Platypus, Zig 0.17, Nim with nimble, Lua 5.4 with LuaRocks, Dart 3.8 or later, R with jsonlite and testthat, Julia, Elixir with Erlang/OTP, PHP 8 with the FFI extension and Composer, the `wasm32-unknown-unknown` Rust target, and the `wasm-bindgen` command at the version `crates/bindings/wasm/Cargo.toml` pins. The Swift package's manifest is `Package.swift` at the repository root, because SwiftPM reads a package only from there.

The Rust side lives in `crates/bindings`: `core` reads the request and writes the result, and `c`, `elixir`, `python`, and `wasm` expose it to each language. None of these crates is published to crates.io.

[c]: c/README.md
[csharp]: csharp/README.md
[d]: d/README.md
[dart]: dart/README.md
[elixir]: elixir/README.md
[go]: go/README.md
[haskell]: haskell/README.md
[java]: java/README.md
[js]: js/README.md
[julia]: julia/README.md
[lua]: lua/README.md
[nim]: nim/README.md
[ocaml]: ocaml/README.md
[perl]: perl/README.md
[php]: php/README.md
[python]: python/README.md
[r]: r/README.md
[ruby]: ruby/README.md
[swift]: swift/README.md
[zig]: zig/README.md

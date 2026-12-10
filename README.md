# Darl

Darl is a typed data representation language, where types are schemas. It checks configurations written in Darl, JSON, TOML, YAML, or KDL against a schema: types, required and unknown keys, defaults, and cross-field constraints such as `world_size == tensor * pipeline * data`, with every error pointing at the line that caused it.

> **Status:** experimental. The `darl` tool is version 0.0.1 and implements version 0.0.1 of the language; both may still change in incompatible ways before 1.0.

## Example

A schema declares types and the constraints between fields:

```text
type Precision = enum { fp32, bf16, fp16, fp8 }

parallelism {
  tensor: Int where 1 <= it <= 8
  pipeline: Int
  data: Int where it >= 1
  world_size: Int where it == tensor * pipeline * data
}

precision: Precision = bf16
checkpoint_every: Duration where it >= 5m
data_path: String
```

A configuration may be Darl, where quantities such as `30m` and `512MiB` are literals:

```text
#:schema ./training.schema.darl

parallelism {
  tensor: 8
  pipeline: 4
  data: 2
  world_size: 64
}

checkpoint_every: 30m
data_path: "/datasets/pile"
```

Or an existing JSON, TOML, YAML, or KDL file, checked the same way. This one misspells a value and a key:

```json
{
  "parallelism": { "tensor": 8, "pipeline": 4, "data": 2, "world_size": 64 },
  "checkpoint_every": "30m",
  "precision": "bf61",
  "data_pth": "/datasets/pile"
}
```

```text
$ darl check-config broken.json --schema training.schema.darl
error[DRL2005 not-in-enum]: `precision`: "bf61" is not one of fp32, bf16, fp16, fp8
 --> broken.json:4:16
  |
4 |   "precision": "bf61",
  |                ^^^^^^
 --> training.schema.darl:1:18
  |
1 | type Precision = enum { fp32, bf16, fp16, fp8 }
  |                  ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ expected by this type
  = note: did you mean `bf16`?

error[DRL2004 unknown-key]: `data_pth`: unknown key
 --> broken.json:5:3
  |
5 |   "data_pth": "/datasets/pile"
  |   ^^^^^^^^^^ not in the schema
  = note: did you mean `data_path`?

error[DRL2003 missing-field]: `data_path`: required field is missing
  --> broken.json:1:1
   |
 1 | {
   | ^ needs `data_path`
  --> training.schema.darl:12:1
   |
12 | data_path: String
   | ^^^^^^^^^ required here

error: 3 problems found
```

Darl keeps its syntax small: numbers, quantities, strings, symbols, booleans, `null`, lists, and objects. Addresses, versions, and dates are written as strings, and the schema gives them their type, so `host: "10.0.0.1"` against `host: IPv4` is checked as strictly as a dedicated literal would be. A small config can also carry its own types, as in `workers: Int = 8 where it >= 1`, without a separate schema.

## Install

```bash
cargo install darl
```

This installs the `darl` command; `cargo install --git https://github.com/darllang/darl darl` builds the latest source instead. To use Darl from Rust, `cargo add darl --no-default-features` adds the library without the dependencies of the command, which the default `cli` feature brings.

## Commands

| Command             | What it does                                       |
|---------------------|----------------------------------------------------|
| `darl check-config` | check configurations against a schema              |
| `darl check-schema` | check a schema on its own                          |
| `darl check-compat` | check a new schema accepts every old configuration |
| `darl export`       | check, then write JSON, TOML, YAML, or KDL         |
| `darl convert`      | convert JSON, TOML, YAML, or KDL to Darl           |
| `darl fmt`          | reprint Darl files and schemas in standard layout  |
| `darl infer-schema` | infer a schema from sample configurations          |
| `darl json-schema`  | write a schema as JSON Schema for editors          |
| `darl lsp`          | run a language server for editors                  |
| `darl explain`      | print what a diagnostic code means                 |

Run `darl <command> --help` for every option. Highlights of `check-config`:

- **Layering.** Files merge in order, later ones overriding earlier ones key by key: `darl check-config base.json prod.toml --schema app.schema.darl`. `--set server.port=80` overrides on top, and `--env` reads the environment variables the schema claims, such as `port: Int @env("PORT")`.
- **Holes.** `${NAME}` holes are bound with `--bind NAME=VALUE`, and `${root.path}` holes read another location. A value supplied when checking is a field whose default is a hole, such as `gpus: Int = ${GPUS} where it >= 1`, so configurations need not mention it. A constraint that reads an unbound hole is deferred instead of failed; `--contracts <file>` writes deferred constraints as JSON, each with its residual, the constraint with every known value written in ([section 6.11](docs/spec.md#611-residual-contracts)); a deferred constraint that only compares holes with literals is decided by its ranges, proved or shown with a failing value; `--smt <dir>` writes the rest as SMT-LIB 2 for any solver, and `--prover <command>` decides them for every binding ([the prover protocol](docs/guide.md#decide-deferred-constraints)).
- **Template mode.** `--template` reads `${NAME}` and `${root.path}` in JSON, TOML, YAML, and KDL strings as holes, with `$$` for a literal `$`.
- **Warnings for any configuration.** Without a schema rule, `check-config` warns about YAML 1.1 readings such as `no` and `0755`, numbers that readers holding them as doubles or 64-bit integers would change, secrets written as plain text, and layers that change a value's kind or repeat it (`DRL3001` to `DRL3006`). `--allow CODE` leaves one out, by code or by name, such as `--allow plain-secret`. Every code has a section in [Diagnostic codes](crates/darl/docs/codes.md), which `darl explain DRL3003` prints.
- **Non-object documents.** `--type '[User]'` checks a document that is a single value, such as a list of records.
- **Machine-readable output.** `--format json` prints one JSON diagnostic per line, and `--format sarif` one SARIF 2.1.0 log for CI code scanning.

The commands that write a file, `convert`, `export`, `infer-schema`, and `json-schema`, take `-o <file>` and never replace an existing file without `--force`. `convert --split` writes each document of a YAML stream to its own file, and `fmt --check` writes nothing and fails on any file that is not formatted.

`check-compat` compares two versions of a schema, `darl check-compat app.schema.darl --against old/app.schema.darl`, and reports each breaking change with a configuration the old version accepts and the new one rejects. With `--prover <command>`, it also decides changed `where` clauses that are not simple ranges: a change the prover proves keeps every old value is not reported, and one it refutes comes with an example. Without one, or when it cannot start, such changes are reported as not proven, and `--undecided <file>` writes them as JSON for a prover to try.

`json-schema` writes a schema as JSON Schema 2020-12, so editors and validators that read JSON Schema, such as the YAML extension of VS Code, check configurations as they are typed: `darl json-schema app.schema.darl -o app.schema.json`. Each type becomes the JSON Schema that accepts what Darl reads from JSON, a `where` clause becomes `minimum`, `maxLength`, `pattern`, and the like where it only compares `it` with literals, and a clause that names another field is kept as a `$comment`, so `check-config` stays the full check.

`lsp` runs a language server on standard input and output. It checks each open file as it is typed, shows a field's type, default, and `where` clause on hover, completes keys and enum members, goes from a key to its field in the schema and from a type name to its declaration, offers a fix for a misspelled key, type, or enum member, and formats Darl files and schemas as `fmt` does. In a schema it completes and describes type names. A Darl file names its schema with `#:schema`. JSON, TOML, YAML, and KDL files are checked only when the `schemas` setting gives them a schema, so the other files of a workspace are left alone; the setting maps a schema path to patterns matched from the workspace root, sent as initialization options or in the `darl` settings section:

```json
{ "schemas": { "app.schema.darl": ["deploy/*.yaml", "app.json"] } }
```

A schema open in the editor is read as the editor holds it, so editing it rechecks the open files it applies to before it is saved; other schemas are read from disk.

`examples/` has two complete setups: `training` checks a distributed training job, and `service` combines a base file, a production overlay, holes, and environment variables.

## Editors

`editors/` has two packages built on `darl lsp`:

- [VS Code](editors/vscode/README.md): highlighting, and the server's diagnostics, hover, completion, and formatting, with a `darl.schemas` setting for JSON, TOML, and YAML files.
- [tree-sitter](editors/tree-sitter-darl/README.md): a grammar for data files and schemas, with highlight queries, for Neovim, Helix, Zed, and other editors that read tree-sitter grammars. These editors start `darl lsp` as they start any language server.

`make editors-test` runs both packages' tests. They are not yet published to their registries.

## Use Darl from other languages

Applications in twenty languages, among them C, C#, Go, Java, JavaScript and TypeScript, Python, Ruby, and Swift, can load a configuration, check it against its schema, and read it as native data, with the same checks and diagnostics as `darl check-config`:

```python
import darl

config = darl.load("app.toml", schema="app.schema.darl")
```

The [bindings guide](bindings/README.md) shows each language and the JSON request every binding shares. They are not yet published to their package registries; build them with `make bindings`.

## Specification

- [Getting started](docs/guide.md): a walk from installing Darl to checking your own files.
- [Language specification](docs/spec.md): syntax, values, documents, schemas, predicates, checking, and versioning.
- `crates/core/tests/cases`: valid and invalid Darl documents, run by the test suite.
- [Format readers](crates/bridges/README.md): how JSON, TOML, YAML, KDL, and environment variables become Darl values, with each format's rule table in its crate.
- [Roadmap](ROADMAP.md): planned language features and tooling.

## Crates

Crates are listed in layer order under `crates/`; each depends only on the ones above it. Readers for other formats are grouped under `bridges/`, since they are not part of the language.

```text
crates/
├── core/      darl-core: the language, with values, syntax, schemas, checking
├── bridges/   files of other formats into Darl values, and values back out
├── load/      darl-load: loading files or text, layering, and checking them
├── darl/      darl: the `darl` command, and the library re-exported
└── bindings/  the Rust side of the bindings for other languages, not published
```

| Crate         | Role                                                   |
|---------------|--------------------------------------------------------|
| `darl-core`   | the language, one module per layer, listed below       |
| `darl-json`   | JSON into Darl values, and values out as JSON          |
| `darl-toml`   | TOML 1.1 into Darl values                              |
| `darl-yaml`   | YAML 1.2 into Darl values                              |
| `darl-kdl`    | KDL 2.0 and 1.x into Darl values                       |
| `darl-load`   | files or text, env variables, and layers, checked      |
| `darl`        | the `darl` command, and `darl-core` re-exported        |

The `darl-core` crate, which `darl` re-exports, has one module per layer, each depending only on the ones above it:

| Module       | Role                                                      |
|--------------|-----------------------------------------------------------|
| `value`      | values, provenance, source map, paths, and holes          |
| `diagnostic` | coded diagnostics and rustc-style rendering               |
| `schema`     | the schema model: types and `where` predicates            |
| `syntax`     | the Darl parser and printer, and edits that keep comments |
| `sema`       | schema imports and validation, checking, and lints        |
| `protocol`   | the prover protocol, behind the `protocol` feature        |
| `serde`      | values into Rust types, behind the `serde` feature        |

## License

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option. Unless you state otherwise, any contribution you submit for inclusion in this project, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.

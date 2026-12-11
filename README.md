# Darl

Darl is a typed data representation language, where types are schemas. It checks configurations written in Darl, JSON, TOML, YAML, or KDL against a schema: types, required and unknown keys, defaults, and cross-field constraints such as `world_size == tensor * pipeline * data`, with every error pointing at the line that caused it.

> **Status:** experimental. The `darl` tool is version 0.1.0 and implements version 0.1.0 of the language; both may still change in incompatible ways before 1.0.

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
  tensor = 8
  pipeline = 4
  data = 2
  world_size = 64
}

checkpoint_every = 30m
data_path = "/datasets/pile"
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

Darl's syntax stays small: addresses, versions, and dates are strings that the schema types, so `host = "10.0.0.1"` against `host: IPv4` is checked strictly. A small config can carry its own types, as in `workers: Int = 8 where it >= 1`.

## Install

```bash
cargo install darl
```

From Rust, `cargo add darl --no-default-features` adds the library without the command.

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

Run `darl <command> --help` for every option. `check-config` also:

- **layers files**, later ones overriding earlier ones key by key, with `--set server.port=80` and `--env` on top;
- **fills holes** such as `${GPUS}` with `--bind GPUS=8`, and defers a constraint that reads an unbound one, deciding it by its ranges or with an external prover ([the guide](docs/guide.md#decide-deferred-constraints));
- **warns without a schema rule** about YAML 1.1 readings such as `no`, numbers that lose precision, and plain-text secrets ([diagnostic codes](crates/darl/docs/codes.md));
- **prints JSON or SARIF** with `--format json` or `--format sarif`, for tools and CI code scanning.

`check-compat app.schema.darl --against old/app.schema.darl` reports each breaking change with a configuration the old schema accepts and the new one rejects. `examples/` has two complete setups: a training job, and a service with a production overlay, holes, and environment variables.

## Editors

`darl lsp` checks files as they are typed, with hover, completion, go to definition, quick fixes for misspelled names, and formatting. A Darl file names its schema with `#:schema`; other formats are checked when the `schemas` setting maps them to one, by patterns from the workspace root:

```json
{ "schemas": { "app.schema.darl": ["deploy/*.yaml", "app.json"] } }
```

`editors/` has a [VS Code extension](editors/vscode/README.md) and a [tree-sitter grammar](editors/tree-sitter-darl/README.md) for Neovim, Helix, Zed, and others; neither is published yet. Editors that read JSON Schema can use `darl json-schema app.schema.darl -o app.schema.json` instead.

## Use Darl from other languages

Twenty languages, among them C, C#, Go, Java, JavaScript, Python, Ruby, and Swift, load and check a configuration with the same diagnostics as `darl check-config`:

```python
import darl

config = darl.load("app.toml", schema="app.schema.darl")
```

See the [bindings guide](bindings/README.md); they are not yet published, so build them with `make bindings`.

## Documentation

- [Getting started](docs/guide.md): from installing Darl to checking your own files.
- [Language specification](docs/spec.md): syntax, values, schemas, predicates, checking, and versioning.
- [Format readers](crates/bridges/README.md): how JSON, TOML, YAML, KDL, and environment variables become Darl values.
- [Roadmap](ROADMAP.md): planned language features and tooling.

## License

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option. Unless you state otherwise, any contribution you submit for inclusion in this project, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.

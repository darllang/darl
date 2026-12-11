# Getting started with Darl

This guide takes you from installing Darl to checking real configuration files. Each step builds on the one before; the [language specification](spec.md) has the full rules.

## Install

```bash
cargo install darl
```

This installs the `darl` command; `cargo install --git https://github.com/darllang/darl darl` builds the latest source instead.

## Write a schema

A schema says what a configuration may contain. Save this as `server.schema.darl`:

```text
#:darl 0.0

type Port = Int where 1 <= it <= 65535

host: IPv4 | String
port: Port = 8080
timeout: Duration where it <= 60s
workers = 4 where it >= 1
mode: enum { fast, safe } = safe
```

- `type Port = Int where ...` names a type with a constraint, used like any builtin type.
- `host: IPv4 | String` accepts an address, or any other string such as a host name.
- `port: Port = 8080` gives a default, used when the configuration leaves the field out.
- `workers = 4` leaves out the type, so it is inferred from the default: `Int`.
- `where` clauses constrain values, and may read other fields.

Check the schema on its own:

```text
$ darl check-schema server.schema.darl
ok: server.schema.darl is a valid schema
```

## Write a configuration

Save this as `server.darl`. The `#:schema` line names the schema, so you do not have to pass it:

```text
#:darl 0.0
#:schema ./server.schema.darl

host = "10.0.0.1"
timeout = 30s
mode = fast
```

Strings are always quoted. Quantities such as `30s` and `512MiB` are written bare, and so are names from a fixed set, such as `fast`.

```text
$ darl check-config server.darl
ok: no errors; 3 constraints proved
```

## Read the errors

When something is wrong, every problem is reported at once, each pointing at the line in the configuration and the rule in the schema that it breaks:

```text
$ darl check-config broken.darl
error[DRL2001 constraint-violated]: `port`: 70000 violates a constraint
 --> broken.darl:4:7
  |
4 | port: 70000
  |       ^^^^^
 --> ./server.schema.darl:3:23
  |
3 | type Port = Int where 1 <= it <= 65535
  |                       ^^^^^^^^^^^^^^^^ this condition is false

error: 1 problem found
```

Each error has a code and a short name, such as `DRL2001 constraint-violated`; `darl explain DRL2001` says what it means. Add `--format json` for one JSON object per diagnostic, for editors, or `--format sarif` for a SARIF log that CI code scanning, such as GitHub's, shows on the lines it points at.

## Check the files you already have

Darl checks JSON, TOML, YAML, and KDL files with the same schema, so you can start without rewriting anything:

```json
{
  "host": "db.internal",
  "timeout": "30s",
  "mode": "safe"
}
```

```text
$ darl check-config server.json --schema server.schema.darl
ok: no errors; 3 constraints proved
```

The schema gives `"30s"` its meaning: where it asks for a `Duration`, the string is read as one, and where it asks for an `IPv4`, `"10.0.0.1"` is read as an address.

## Layer configurations

Several files merge in order, later ones overriding earlier ones key by key, and `--set` overrides on top. Here `prod.yaml` holds `port: 9000`:

```text
$ darl check-config server.json prod.yaml --schema server.schema.darl --set mode=fast
ok: no errors; 3 constraints proved
```

## Hand the result to an application

`export` checks the configuration and writes it as JSON, with every default filled in, for a program to read; `--to toml`, `--to yaml`, and `--to kdl` write those formats instead, and `-o out.toml` picks TOML from the file name. Nothing is written unless the configuration conforms, and nothing is changed to fit a format: a value the format has no form for, such as `null` in TOML or a number TOML's 64-bit types would round, is refused with its path. Typed values such as `30s` become their canonical strings; TOML keeps dates and times as its own, YAML writes annotations as tags such as `!Ref`, and KDL as type annotations such as `(Ref)`. KDL has one shape for a list of one item and for its item alone, so a KDL file reads back as exported only with the same schema, which tells the two apart.

```text
$ darl export server.json prod.yaml --schema server.schema.darl --set mode=fast
{
  "host": "db.internal",
  "timeout": "30s",
  "mode": "fast",
  "port": 9000,
  "workers": 4
}
```

## Decide deferred constraints

A constraint that reads a hole with no value yet is deferred, and `--contracts contracts.json` writes each one with its residual: the constraint with every known value written in, and each hole it waits for as a variable with its kind and the constraints its type adds. With `tensor = 4` and `world_size = 8`, the clause `it == tensor * 2 && it <= gpus` leaves `8 <= v1`, where `v1` is the hole `GPUS`, an `Int`. A residual reads nothing but its variables and literals, so a tool can decide it without the configuration or the schema.

A residual that only compares each hole with literals, such as `8 <= v1` or `1 <= v1 <= 64`, is decided by its ranges with no other tool: it is proved when every value the hole's type allows meets it, and otherwise the deferral notice shows a value that fails, such as `fails when GPUS = 7`. A residual of another form, such as `8 % v1 == 0`, stays deferred.

`--smt <dir>` writes each deferred residual as an SMT-LIB 2 script for any solver, and `--prover <command>` decides them with any program that speaks this protocol, one JSON object per line each way, such as `darl-knight prove`. For each residual, `darl` writes:

```json
{"protocol": 1, "residual": {"condition": "8 <= v1", "variables": [{"name": "v1", "hole": "GPUS", "kind": "Int", "constraints": []}]}}
```

The prover answers with one of:

```json
{"verdict": "holds"}
{"verdict": "fails", "binding": {"GPUS": "4"}}
{"verdict": "unknown", "reason": "too hard"}
```

A request with no `protocol` key is version 1; a prover should answer `unknown` to a version newer than it reads. The `protocol` feature of the `darl` crate reads and writes these lines, and `darl::sema::residual_query` gives a residual's SMT-LIB form, so a prover written in Rust can reuse both.

A constraint that holds for every binding counts as proved; for one that fails, the deferral notice shows the binding. A kind is `Bool`, `Int`, `Decimal`, `String`, `Duration` (counted in nanoseconds), or `Size` (counted in bytes); a quantity of a schema's own units is a `Decimal` of its base unit.

`check-compat --undecided changes.json` writes each changed `where` clause nothing decided in the same form: its path, the old and new clauses, and a residual over `it`, the value both read, that holds for every value exactly when the change keeps every old value.

## Move a file to Darl

`convert` writes an existing file as Darl, keeping its comments. With a schema, strings it types become typed literals, so `"30s"` becomes `30s`:

```text
$ darl convert server.json --schema server.schema.darl -o server-json.darl
wrote server-json.darl
```

`convert` never replaces an existing file unless you pass `--force`.

## Where to go next

- `darl fmt` reprints Darl files and schemas in the standard layout.
- `darl infer-schema` infers a schema from sample configurations, for you to review.
- `darl check-compat new.schema.darl --against old.schema.darl` reports changes that would break configurations the old schema accepted.
- `def even(n) = n % 2 == 0` names a constraint to reuse in `where` clauses, as `where even(it)`.
- Holes (`${NAME}`, filled with `--bind NAME=VALUE`), environment variables (`@env("PORT")`), infinity (`inf`), and annotations (`@Ref`) are described in the [language specification](spec.md).
- How each format is read is in the [format readers](../crates/bridges/README.md).

# Bridges

The crates in this directory read files of other formats into Darl values, so a schema can check them as it checks Darl itself, and write checked values back out for `darl export`. Reading and writing other formats is part of the toolchain rather than the language: the [language specification](../../docs/spec.md) defines Darl's own syntax, values, schemas, and checking.

| Crate                 | Reads and writes                     |
|-----------------------|--------------------------------------|
| [`darl-json`](json)   | JSON                                 |
| [`darl-toml`](toml)   | TOML 1.1                             |
| [`darl-yaml`](yaml)   | YAML 1.2                             |
| [`darl-kdl`](kdl)     | KDL 2.0, and reads 1.x               |

Each format crate specifies its rules in its own `docs/spec.md`; environment variables are read by the [`darl`](../darl) command, which also layers every source into one configuration, under the rules in [`docs/env.md`](../darl/docs/env.md). Darl text itself is read by the `darl-core` crate under one rule, N1: every construct as parsed.

## Rule kinds

Every source construct matches exactly one rule, and each format's table is complete for the format version it names. Rule IDs are stable and never reused.

| Kind     | Meaning                                    | Outcome                 |
|----------|--------------------------------------------|-------------------------|
| exact    | maps directly; no information lost         | value                   |
| guided   | typed only when a schema asks for a type   | value; maybe elaborated |
| lossy    | accepted, but meaning may differ elsewhere | value + warning         |
| rejected | cannot be represented in Darl              | error                   |

- No guessing. Without a schema, a string stays a string.
- Guided rules parse strings with the Darl literal grammar, so JSON `"30s"` and Darl `30s` mean the same thing ([Guided readings](#guided-readings)).
- Rejected is preferred over lossy whenever a value would change meaning silently.
- Values are kept exactly as written: no number is rounded, and there is no binary floating-point kind. NaN and infinities are rejected by every format.

## Reading past rejections

Only malformed input stops a file. A value a rule rejects is reported, and reading goes on, so every problem in a file is found at once and the rest of it is still checked:

- A duplicate key keeps its first value (J9, Y13), a repeated KDL node its first (K7), and a KDL property clashing with a child gives way to the child (K9).
- A YAML tag with no Darl form is read as if the value had none (Y11).
- Anything else a rule rejects, such as NaN or an exponent too large, leaves a placeholder that checks skip, so it is reported once rather than again as a missing field.

A YAML mapping or sequence used as a key (Y10), a YAML stream of several documents where one is expected, and too many aliases still stop a file. Each reader has a strict entry point, such as `parse_json`, that stops at the first problem instead, and a reading one, such as `read_json`, that returns the value with every problem.

## Diagnostic codes

A translation error is `DRL1fnn`, where `f` is the format and `nn` the rule number: 1 JSON, 2 TOML, 3 YAML, 4 environment, 6 KDL; 5 is reserved for Darl, whose one rule rejects nothing and whose syntax codes are `DRL00nn`. For example, rule J6 is `DRL1106`. Other malformed input is the format's syntax code, `DRL1f00`.

## Template mode

JSON, TOML, YAML, and KDL have no hole syntax. In template mode, which `darl check-config --template` turns on, a string containing `${` is read as Darl holes (rules J10, T14, Y14, K18): `${NAME}` and `${root.path}` are holes, and `$$` is a literal `$`. A string that is only a hole becomes a Hole; a string with text around its holes becomes a Template. Outside template mode, such strings stay plain strings. A malformed hole, such as `${HOST` or `${a b}`, is the template rule's error code, such as `DRL1110` for JSON.

Holes are never read in keys. How holes are typed and bound is defined in [Checking](../../docs/spec.md#6-checking).

## Guided readings

A guided rule leaves a value as written until a schema asks for a type; then the value is read as that type, as defined in [section 6.4](../../docs/spec.md#64-guided-readings). Environment variables are always strings, so they also get the Int and Bool readings defined there.

## Resource limits

Hostile or broken input fails with a diagnostic instead of exhausting the stack or memory. Tools may lower or raise each limit.

| Limit                                       | Default  |
|---------------------------------------------|----------|
| nesting depth (blocks, labels, lists, maps) | 128      |
| source size                                 | 64 MiB   |
| nodes produced by alias expansion           | 1000000  |
| nodes in one merged or elaborated tree      | 10000000 |
| digits in one number                        | 4096     |

## Conformance

- Each format crate keeps its cases in `tests/cases/`, one or more per rule, named `<ID>-<slug>.<ext>`. Malformed input that no rule covers is named `syntax-<slug>.<ext>`.
- A case that translates has its expected value, as JSON, in `<ID>-<slug>.expected.json`, and some value in it must come from the rule the case is named after. A case without one must fail with its rule's code, or with the format's syntax code.
- The rule table in each crate's `docs/spec.md` must list exactly the rules the crate implements; the tests read it from there.
- The tests fail if any rule ID in a table has no case, or if a crate's rule list differs from its table.

# JSON (RFC 8259) mapping

How `darl-json` reads JSON into Darl values: every construct matches exactly one rule below. The rule kinds, diagnostic codes, and template mode shared by every format are in the [bridges overview](../../README.md). A rejected rule `n` reports `DRL11nn`.

## Rules

| ID  | Source construct                      | Darl result         | Kind     |
|-----|---------------------------------------|---------------------|----------|
| J1  | object                                | Object              | exact    |
| J2  | array                                 | List                | exact    |
| J3  | string                                | String              | guided   |
| J4  | integer, any size                     | Int                 | exact    |
| J5  | number with fraction or exponent      | Decimal, as written | exact    |
| J6  | exponent beyond 64 bits               | error               | rejected |
| J7  | `true` / `false`                      | Bool                | exact    |
| J8  | `null`                                | Null                | exact    |
| J9  | duplicate key in one object           | error               | rejected |
| J10 | string containing `${`, template mode | Hole or Template    | guided   |

## Tests

The tests read the table above and check that it lists exactly the rules this crate implements, and that every rule has at least one case in `tests/cases`, named `<ID>-<slug>.json`.

## Output

A checked configuration, with defaults filled in and every hole bound, is written as JSON this way:

| Darl kind                 | JSON                        |
|---------------------------|-----------------------------|
| Int, Decimal              | number, every digit written |
| Symbol, String            | string                      |
| Duration, Date, and other | canonical string, such as   |
| typed scalars             | `"30s"`                     |
| Null                      | `null`                      |

Many JSON readers round numbers to 64-bit integers or binary floating point; Darl never does. JSON has no infinity and no annotations, so a configuration holding either is not written as JSON at all.

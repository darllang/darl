# TOML 1.1 mapping

How `darl-toml` reads TOML 1.1 into Darl values: every construct matches exactly one rule below. The rule kinds, diagnostic codes, and template mode shared by every format are in the [bridges overview](../../README.md). A rejected rule `n` reports `DRL12nn`.

## Rules

| ID  | Source construct                      | Darl result          | Kind     |
|-----|---------------------------------------|----------------------|----------|
| T1  | table or inline table                 | Object               | exact    |
| T2  | dotted key                            | nested Object        | exact    |
| T3  | array                                 | List                 | exact    |
| T4  | array of tables                       | List of Object       | exact    |
| T5  | string, any of the four forms         | String               | guided   |
| T6  | integer, any radix                    | Int                  | exact    |
| T7  | float, finite                         | Decimal, as written  | exact    |
| T8  | `nan`                                 | error                | rejected |
| T9  | boolean                               | Bool                 | exact    |
| T10 | offset datetime                       | DateTime with offset | exact    |
| T11 | local datetime                        | DateTime, no offset  | exact    |
| T12 | local date                            | Date                 | exact    |
| T13 | local time                            | Time                 | exact    |
| T14 | string containing `${`, template mode | Hole or Template     | guided   |
| T15 | `inf`, `+inf`, `-inf`                 | Infinity             | exact    |

## Notes

Fractional seconds (T10, T11, T13) keep every written digit, and offsets keep their spelling. Floats and datetimes are read from their source text rather than the parser's binary values. TOML 1.1's shorthands normalize to Darl's single spelling: a space or `t` separator becomes `T`, `z` becomes `Z`, and a time written without seconds gains `:00`. TOML has no null.

## Tests

The tests read the table above and check that it lists exactly the rules this crate implements, and that every rule has at least one case in `tests/cases`, named `<ID>-<slug>.toml`.

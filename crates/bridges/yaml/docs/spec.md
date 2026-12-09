# YAML 1.2 mapping

How `darl-yaml` reads YAML 1.2 into Darl values: every construct matches exactly one rule below. The rule kinds, diagnostic codes, and template mode shared by every format are in the [bridges overview](../../README.md). A rejected rule `n` reports `DRL13nn`.

Plain scalars resolve under the YAML 1.2 core schema. Rules Y6 and Y7 flag YAML 1.1 forms, because many deployed parsers still read 1.1.

## Rules

| ID  | Source construct                           | Darl result            | Kind     |
|-----|--------------------------------------------|------------------------|----------|
| Y1  | mapping                                    | Object                 | exact    |
| Y2  | sequence                                   | List                   | exact    |
| Y3  | quoted or block scalar                     | String                 | guided   |
| Y4  | plain scalar: core-schema null/bool/number | Null / Bool / number   | exact    |
| Y5  | plain scalar: other text                   | String                 | guided   |
| Y6  | 1.1-only bool (`yes`, `no`, `on`, `off`)   | String                 | lossy    |
| Y7  | 1.1-only number (`0755`, `1:30`)           | String                 | lossy    |
| Y8  | alias                                      | copy of anchor value   | exact    |
| Y9  | merge key `<<`                             | merged Object          | exact    |
| Y10 | mapping, sequence, or alias as a key       | error                  | rejected |
| Y11 | `!!set`, `!!omap`, other unknown tags      | error                  | rejected |
| Y12 | `.nan`                                     | error                  | rejected |
| Y13 | duplicate key in one mapping               | error                  | rejected |
| Y14 | scalar containing `${`, template mode      | Hole or Template       | guided   |
| Y15 | document in a multi-document stream        | one root each          | exact    |
| Y16 | `.inf` / `+.inf` / `-.inf`                 | Infinity               | exact    |
| Y17 | local tag `!Name` on any value             | annotation `@Name`     | exact    |
| Y18 | plain key read as number, bool, null       | key spelled as written | lossy    |
| Y19 | `!!timestamp` scalar                       | DateTime or Date       | exact    |
| Y20 | `!!binary` scalar                          | `@binary` on its text  | exact    |

## Notes

- Under Y9, explicit keys override merged keys; merging anything but mappings is `DRL1309`.
- Under Y17, a tagged scalar's content is text for the tag's reader to interpret, so `!Ref 5` marks the string `"5"`. A local tag whose name is not an identifier, and every secondary tag but the core ones (`!!str`, `!!int`, `!!float`, `!!bool`, `!!null`, `!!map`, `!!seq`), is rule Y11, except `!!timestamp` (Y19) and `!!binary` (Y20).
- Under Y19, a timestamp is read in Darl's single spelling: a space or `t` before the time becomes `T`, `z` becomes `Z`, a space before the offset is dropped, and an offset of hours only, such as `-5`, becomes `-05:00`. Under Y20, the base64 text is kept, without its line breaks, under the annotation `@binary`, so a schema can say `logo: @binary String`.
- Under Y10, a mapping, sequence, or alias used as a key is an error. Under Y18, a plain key the core schema reads as a number, boolean, or null, such as `200:` or `true:`, is kept as written, as JSON tools read it, so `200:` is the key `"200"`; it is lossy because a YAML 1.2 reader sees an integer key.
- Under Y15, each document gets its own root, and a schema applies to each document separately. A stream with several documents where one is expected is `DRL1315`. An empty stream is an empty Object.
- Alias expansion counts toward the node limit in the [bridges overview](../../README.md#resource-limits); past it is `DRL4003`.

## Tests

The tests read the table above and check that it lists exactly the rules this crate implements, and that every rule has at least one case in `tests/cases`, named `<ID>-<slug>.yaml`.

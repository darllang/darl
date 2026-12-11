# KDL 2.0 mapping

How `darl-kdl` reads KDL 2.0, and documents still written in KDL 1.x, into Darl values: every construct matches exactly one rule below. The rule kinds, diagnostic codes, and template mode shared by every format are in the [bridges overview](../../README.md). A rejected rule `n` reports `DRL16nn`.

KDL nodes carry a name, positional arguments, properties, and children, which has no single natural mapping onto objects. The rules map each node shape directly when the shape is unambiguous, let a schema decide when the shape depends on how many arguments or repeats happen to be written, and fall back to a lossless general form otherwise.

## Rules

| ID  | Source construct                          | Darl result              | Kind     |
|-----|-------------------------------------------|--------------------------|----------|
| K1  | node: one argument only                   | entry `name = value`     | guided   |
| K2  | node: two or more arguments only          | entry `name = [values]`  | guided   |
| K3  | node: properties or children, no args     | block `name { ... }`     | exact    |
| K4  | node: string args, plus props or children | labelled block           | exact    |
| K5  | node: nothing but its name                | empty Object             | guided   |
| K6  | node: any other shape                     | general form (below)     | exact    |
| K7  | siblings repeating a name, unlabelled     | List if schema says so   | guided   |
| K8  | property repeated on one node             | rightmost value          | lossy    |
| K9  | property and child with the same name     | error                    | rejected |
| K10 | string, any form                          | String                   | guided   |
| K11 | integer, any radix                        | Int                      | exact    |
| K12 | decimal number                            | Decimal, as written      | exact    |
| K13 | `#true` / `#false` / `#null`              | Bool / Null              | exact    |
| K14 | `#nan`                                    | error                    | rejected |
| K15 | annotation with a Darl type               | that typed value         | exact    |
| K16 | annotation KDL reserves (`u8`, `url`)     | value; annotation kept   | lossy    |
| K17 | slashdash `/-`                            | nothing; kept as comment | exact    |
| K18 | string containing `${`, template mode     | Hole or Template         | guided   |
| K19 | KDL 1.x document                          | read with 1.x syntax     | exact    |
| K20 | `#inf` / `#-inf`                          | Infinity                 | exact    |
| K21 | any other annotation `(Name)`             | annotation `@Name`       | exact    |

A rule whose result is `nothing` leaves no value of its own, so its cases only need to translate.

## Notes

- **Guided shapes (K1, K2, K5, K7):** with a schema, the field type decides. A list field turns a single argument (K1) or any other single node, such as a block, into a one-element list and an empty node (K5) into an empty list, a Bool field reads an empty node as `true`, and repeated unlabelled nodes (K7) become a list where the field is one; at any other field they are `DRL1607`. Without a schema, the shape follows what is written, and a repeated unlabelled name is an error rather than a guess.
- **General form (K6):** `name { "@args" = [arguments], <properties>, <children> }`. A real property or child named `@args` makes the node an error. K4 needs every argument to be a string; a node with other arguments uses the general form.
- **Versions (K19):** a document that is not valid KDL 2.0 but is valid KDL 1.x, such as one writing `true` rather than `#true`, is read with the 1.x syntax; every other rule applies to it as to a 2.0 document.
- **Annotations (K15, K16, K21):** K15 covers `date`, `time`, `date-time`, `ipv4`, and `ipv6`; a value its annotation cannot read is `DRL1615`. K16 covers the other type annotations KDL 2.0 reserves, such as `(u8)` and `(uuid)`, which describe a type, as a schema does, so the value is kept and the annotation dropped; it also covers an annotation whose name is not an identifier. Under K21 any other annotation marks the value for its reader, so `(Ref)"MyBucket"` is `@Ref "MyBucket"`; on a node, as in `(Ref)owner "Admin"`, it marks the node's value.

## Tests

The tests read the table above and check that it lists exactly the rules this crate implements, and that every rule has at least one case in `tests/cases`, named `<ID>-<slug>.kdl`.

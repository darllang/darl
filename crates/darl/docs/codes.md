# Diagnostic codes

Every diagnostic Darl reports has a code and a short name, such as `DRL2004 unknown-key`. This page has a section per code; `darl explain <code>` prints one, and `--allow` takes either the code or the name. The ranges and the rules for codes are in the [specification](../../../docs/spec.md#612-diagnostic-codes).

## DRL0001 block-in-inline-object

Error. A block inside an inline object.

## DRL0002 duplicate-key

Error. A duplicate key, label, declaration, unit, rest clause, or `env_prefix`.

## DRL0003 empty-schema-directive

Error. `#:schema` without a path.

## DRL0004 hole-in-key

Error. A hole in a key or dotted path.

## DRL0005 invalid-escape

Error. An invalid escape sequence.

## DRL0006 invalid-hole

Error. An invalid hole, neither `${NAME}` nor `${root.path}`.

## DRL0007 invalid-literal

Error. A literal word that is not a number or quantity; quote text.

## DRL0008 misplaced-schema-directive

Error. `#:schema` after the first item.

## DRL0009 multiline-string-indent

Error. A multi-line string line indented less than its closing `"""`.

## DRL0010 multiline-string-start

Error. Text after an opening `"""` on the same line.

## DRL0011 number-out-of-range

Error. A number whose exponent is out of range.

## DRL0012 unexpected-char

Error. An unexpected character; unquoted text must be an identifier or literal.

## DRL0013 unexpected-token

Error. A token that does not fit the grammar at its position.

## DRL0014 unterminated-hole

Error. A hole without `}` on the same line.

## DRL0015 unterminated-string

Error. An unterminated string.

## DRL0016 builtin-redeclared

Error. A builtin type redeclared.

## DRL0017 default-on-optional-field

Error. An optional field with a default.

## DRL0018 declaration-not-at-top

Error. A `type` or `def` declaration below the top level.

## DRL0019 unknown-function

Error. An unknown function or definition in a predicate.

## DRL0020 wrong-argument-count

Error. A function or definition called with the wrong number of arguments.

## DRL0021 invalid-unit

Error. An invalid unit in `Quantity units`.

## DRL0022 invalid-unit-factor

Error. A unit factor that is not a positive number.

## DRL0023 unknown-annotation

Error. An annotation other than `@env`.

## DRL0024 uninferable-default

Error. A default from which no type can be inferred.

## DRL0025 invalid-version

Error. A `#:darl` version that is not `major.minor`.

## DRL0026 unsupported-version

Error. A `#:darl` version the tool does not read: newer than the tool, or a draft version older than the last change to the language.

## DRL0027 misplaced-version-directive

Error. A `#:darl` directive after `#:schema` or an item.

## DRL0028 unknown-directive

Warning. An unknown `#:name` directive before the first item (warning).

## DRL0029 type-in-list

Error. A typed entry inside a list.

## DRL0030 type-in-typed-value

Error. A typed entry inside a typed entry's value.

## DRL0031 invalid-schema-version

Error. A schema `version` that is not a SemVer version.

## DRL1100 json-syntax

Error. Malformed JSON input, which no rule reads; see the [JSON rules](../../bridges/json/docs/spec.md).

## DRL1106 json-exponent-overflow

Error. Rejected by rule J6 of the [JSON rules](../../bridges/json/docs/spec.md): exponent beyond 64 bits.

## DRL1109 json-duplicate-key

Error. Rejected by rule J9 of the [JSON rules](../../bridges/json/docs/spec.md): duplicate key in one object.

## DRL1110 json-template

Error. Rule J10 of the [JSON rules](../../bridges/json/docs/spec.md): string containing `${`, template mode, read as Hole or Template; this is the error when it cannot be read so.

## DRL1200 toml-syntax

Error. Malformed TOML input, which no rule reads; see the [TOML rules](../../bridges/toml/docs/spec.md).

## DRL1208 toml-not-a-number

Error. Rejected by rule T8 of the [TOML rules](../../bridges/toml/docs/spec.md): `nan`.

## DRL1214 toml-template

Error. Rule T14 of the [TOML rules](../../bridges/toml/docs/spec.md): string containing `${`, template mode, read as Hole or Template; this is the error when it cannot be read so.

## DRL1300 yaml-syntax

Error. Malformed YAML input, which no rule reads; see the [YAML rules](../../bridges/yaml/docs/spec.md).

## DRL1309 yaml-merge

Error. Rule Y9 of the [YAML rules](../../bridges/yaml/docs/spec.md): merge key `<<`, read as merged Object; this is the error when it cannot be read so.

## DRL1310 yaml-key-not-string

Error. Rejected by rule Y10 of the [YAML rules](../../bridges/yaml/docs/spec.md): mapping, sequence, or alias as a key.

## DRL1311 yaml-unknown-tag

Error. Rejected by rule Y11 of the [YAML rules](../../bridges/yaml/docs/spec.md): `!!set`, `!!omap`, other unknown tags.

## DRL1312 yaml-not-a-number

Error. Rejected by rule Y12 of the [YAML rules](../../bridges/yaml/docs/spec.md): `.nan`.

## DRL1313 yaml-duplicate-key

Error. Rejected by rule Y13 of the [YAML rules](../../bridges/yaml/docs/spec.md): duplicate key in one mapping.

## DRL1314 yaml-template

Error. Rule Y14 of the [YAML rules](../../bridges/yaml/docs/spec.md): scalar containing `${`, template mode, read as Hole or Template; this is the error when it cannot be read so.

## DRL1315 yaml-several-documents

Error. Rule Y15 of the [YAML rules](../../bridges/yaml/docs/spec.md): document in a multi-document stream, read as one root each; this is the error when it cannot be read so.

## DRL1400 env-syntax

Error. Malformed environment input, which no rule reads; see the [environment rules](env.md).

## DRL1402 env-unclaimed-under-prefix

Error. Rejected by rule E2 of the [environment rules](env.md): variable under a claimed prefix, no field.

## DRL1600 kdl-syntax

Error. Malformed KDL input, which no rule reads; see the [KDL rules](../../bridges/kdl/docs/spec.md).

## DRL1607 kdl-repeated

Error. Rule K7 of the [KDL rules](../../bridges/kdl/docs/spec.md): siblings repeating a name, unlabelled, read as List if schema says so; this is the error when it cannot be read so.

## DRL1609 kdl-property-and-child

Error. Rejected by rule K9 of the [KDL rules](../../bridges/kdl/docs/spec.md): property and child with the same name.

## DRL1614 kdl-not-a-number

Error. Rejected by rule K14 of the [KDL rules](../../bridges/kdl/docs/spec.md): `#nan`.

## DRL1615 kdl-typed-value

Error. Rule K15 of the [KDL rules](../../bridges/kdl/docs/spec.md): annotation with a Darl type, read as that typed value; this is the error when it cannot be read so.

## DRL1618 kdl-template

Error. Rule K18 of the [KDL rules](../../bridges/kdl/docs/spec.md): string containing `${`, template mode, read as Hole or Template; this is the error when it cannot be read so.

## DRL2001 constraint-violated

Error. A `where` clause is false.

## DRL2002 type-mismatch

Error. A value of a kind its type does not allow.

## DRL2003 missing-field

Error. A required field is missing and has no default.

## DRL2004 unknown-key

Error. A key the record does not list.

## DRL2005 not-in-enum

Error. A string that is not one of an enum's members.

## DRL2006 no-alternative

Error. A value that fits none of a union's alternatives.

## DRL2007 unreadable-string

Error. A string that the expected type's grammar does not read.

## DRL2008 predicate-error

Error. A `where` clause that cannot be evaluated, such as one dividing by zero.

## DRL2009 unitless-quantity

Error. A plain number where a duration or size is expected.

## DRL2101 unknown-type

Error. A type name the schema does not declare.

## DRL2102 type-cycle

Error. Types that refer to each other without a value in between.

## DRL2103 unknown-predicate-field

Error. A `where` clause naming a field that does not exist, or a refinement naming anything but `it`.

## DRL2105 import-declares-fields

Error. An imported schema with a field, record block, rest, or `env_prefix`.

## DRL2106 import-name-clash

Error. A type or definition name declared by two linked files.

## DRL2107 import-cycle

Error. Imports that lead back to a file on the way to them.

## DRL2108 bad-pattern

Error. A `=~` pattern that is not a string literal regular expression.

## DRL2109 map-key-not-string

Error. A map key type that is not a string type.

## DRL2110 default-mismatch

Error. A field default that does not fit the field's type.

## DRL2111 hyphenated-name

Warning. A hyphenated name in a predicate that also reads as a subtraction.

## DRL2112 def-reads-call-site

Error. A definition reading what only a call site has, or a parameter's path into an argument that has none.

## DRL2113 def-recursive

Error. Definitions that use themselves, directly or through others.

## DRL3001 yaml-11-scalar

Warning. A YAML scalar, such as `no` or `0755`, that YAML 1.1 readers read as a boolean or a number, though this reading keeps it a string.

## DRL3002 unsafe-integer

Warning. A JSON or YAML integer beyond 2^53, which readers holding numbers as doubles change, or a Darl or KDL integer beyond 64 bits.

## DRL3003 plain-secret

Warning. A secret as plain text: a string under a key whose last word is `password`, `passwd`, `secret`, `token`, or `credentials`, or `key` after `access`, `api`, `encryption`, `private`, `secret`, or `signing`.

## DRL3004 kind-changed

Warning. A layer that replaces a value with one of another kind, such as a string over a number; `null`, holes, and templates replace anything.

## DRL3005 same-value

Warning. A layer that sets the value a lower layer already has.

## DRL3006 rounded-decimal

Warning. A decimal no double holds, with more digits than a double keeps or beyond its range, which readers holding numbers as doubles change.

## DRL4001 nesting-too-deep

Error. Input nested deeper than the nesting limit.

## DRL4002 number-too-long

Error. A number with more digits than the digit limit.

## DRL4003 yaml-alias-expansion

Error. YAML aliases that expand to more nodes than the alias expansion limit.

## DRL5001 deferred

Info. A constraint or type deferred until a hole is bound (info).

## DRL5002 unused-binding

Error. A binding that no hole reads.

## DRL5003 hole-target-missing

Error. A `${root.path}` hole naming a location that does not exist.

## DRL5004 hole-cycle

Error. `${root.path}` holes that lead back to themselves.

## DRL5005 hole-not-scalar

Error. A hole inside a string bound to a list, an object, or `null`.

## DRL6001 breaking-change

Error. A configuration the old schema accepts and the new one rejects.

## DRL6002 unproven-change

Error. A change not proven to keep every old configuration valid.

## DRL7001 deserialize

Error. A host program's type cannot take a value the schema accepted; reported by `darl::serde`.

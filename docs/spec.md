# Darl language specification

Version 0.1.0 (draft)

**Status:** draft. This specification describes the language that the reference implementation in this repository accepts. The language may still change in incompatible ways before version 1.0.

## Contents

- [Introduction](#introduction): scope, terms, and the conventions of this specification.

1. [Lexical structure](#1-lexical-structure): source text, whitespace, comments, the `#:schema` directive, identifiers, keys, strings, numbers, quantities, and holes.
2. [Values](#2-values): value kinds, exact numbers, quantities and units, typed kinds read from strings, holes and templates, lists, and objects.
3. [Documents](#3-documents): entries, blocks, dotted paths and their merging, inline objects, lists, separators, duplicate keys, paths, and limits.
4. [Schemas](#4-schemas): declarations, fields, defaults, type inference, closed records, type expressions, quantity types, builtin and prelude types, environment claims, and reserved words.
5. [Predicates](#5-predicates): expression grammar and precedence, references, functions, exact arithmetic, quantity literals, missing values, and three-valued logic.
6. [Checking](#6-checking): elaboration order, guided readings, records, unions, values supplied when checking, hole binding, residual contracts, and diagnostic codes.
7. [Versioning](#7-versioning): version names, what a minor version may add, and the `#:darl` header.

- [Appendix: Design notes](#appendix-design-notes): choices a reader might expect to go the other way.

## Introduction

### Scope

Darl is a typed data representation language. This specification defines Darl itself:

- the lexical structure of Darl text;
- the values a document denotes;
- the structure of data documents, including blocks, dotted keys, and paths;
- holes and templates;
- the schema language: declarations, fields, and type expressions;
- the predicate language of `where` clauses;
- checking: how a schema assigns meaning to a configuration, and the diagnostics a check reports;
- how versions of this specification are named.

It does not define:

- how JSON, TOML, YAML, KDL, and environment variables are read into values, template mode for their strings, and how several sources are layered into one configuration: these belong to tools, and the reference implementation documents its rules with its [format readers](../crates/bridges/README.md);
- command-line tools, their options, or their output formats;
- the crates that implement the language.

The conformance cases in [`crates/core/tests/cases`](../crates/core/tests/cases) are examples of valid and invalid documents. They are informative; this specification is normative.

### Terms

- A **document** is one Darl data file. A **schema** is one Darl schema file. Darl files use the extension `.darl`, and schema files end in `.schema.darl`.
- A **configuration** is the value a check is applied to: one document, or several sources layered into one value.
- A **tool** is any program that reads Darl, such as a checker.
- **Checking** a configuration against a schema produces diagnostics, residual contracts, and the checked configuration ([Checking](#6-checking)).

### Conventions

The words "must", "must not", and "may" are normative and are written in plain lower case. Everything else in the chapters is normative unless it is marked as an example or a note.

Grammar is written in this notation:

| Form         | Meaning                              |
|--------------|--------------------------------------|
| `a ::= b`    | the production `a` is defined as `b` |
| `"x"`, `'x'` | the literal text `x`                 |
| `a b`        | `a` followed by `b`                  |
| `a \| b`     | `a` or `b`                           |
| `( ... )`    | grouping                             |
| `a?`         | zero or one `a`                      |
| `a*`         | zero or more `a`                     |
| `a+`         | one or more `a`                      |
| `(* ... *)`  | a note about the production          |

Lower-case names are productions or token classes. `NL` is the newline token, `EOF` the end of input, and `LF`, `CR`, and `TAB` the characters U+000A, U+000D, and U+0009. Blanks between tokens are not written in the grammar.

Examples are written in `text` blocks. A comment after an example line, such as `# DRL0013`, names the diagnostic code the line produces.

## 1. Lexical structure

This chapter describes how Darl source text is split into tokens. Data files and schema files share one lexer and one set of tokens; data files use the operator tokens only in types ([section 1.9](#19-operators)). The grammar notation is explained under [Conventions](#conventions).

### 1.1 Source text

A Darl source is a sequence of Unicode characters encoded as UTF-8. Every token is made of ASCII characters, except the contents of strings and comments, which may hold any character.

A byte order mark, U+FEFF at the very start of a source, is skipped, so files from editors that write one read the same. U+FEFF anywhere else is `DRL0012`.

### 1.2 Lines and whitespace

```text
blank    ::= " " | TAB | CR
newline  ::= LF
```

- Blanks separate tokens and are otherwise ignored. A carriage return is a blank, so a CRLF line ending reads as one newline.
- A newline is a token. It separates items in documents, schemas, and lists ([section 3.4](#34-separators)), so a line break is significant wherever the grammar does not allow it.
- Any other whitespace character, such as a form feed or a non-breaking space, is an unexpected character (`DRL0012`).
- There is no line continuation. A `\` outside a string is `DRL0012`.

### 1.3 Comments

```text
comment  ::= "#" (any character except LF)*
```

A comment runs from `#` to the end of the line and is ignored. The newline that ends it is still a token. A `#` inside a string starts no comment.

```text
port = 8080  # the listening port
```

### 1.4 Directives

```text
directives ::= version_directive? schema_directive?
version_directive ::= "#:darl" blank+ version   (* version is major "." minor *)
schema_directive  ::= "#:schema" blank+ path_text
version    ::= digit+ "." digit+
path_text  ::= (any character except LF)+        (* leading and trailing blanks removed *)
```

- `#:darl` or `#:schema` followed by a blank, a newline, or the end of input is a directive, not a comment. Any other text after the name, as in `#:schemata`, makes the line a plain comment.
- Directives come before the first item of a document, in this order: `#:darl` first, then `#:schema`. Blank lines and comments may come between them and before them.
- `#:darl` names the language version the file was written for ([Versioning](#7-versioning)). A version that is not `major.minor` is `DRL0025`; a version the tool does not read is `DRL0026`; a `#:darl` after `#:schema` or after an item is `DRL0027`. Schema files may start with `#:darl` too.
- `#:schema` names the schema of the file. The path is the rest of the line with surrounding blanks removed, kept as written; resolving it is up to the tool. A `#` later on the line is part of the path. An empty path is `DRL0003`; a `#:schema` after an item is `DRL0008`. Schema files have no `#:schema`: one there is `DRL0013`.
- Any other `#:name` line before the first item is a warning, `DRL0028`, so that names stay free for future directives. It is otherwise read as a comment.

```text
#:darl 0.1
#:schema ./server.schema.darl

name = "api-gateway"
```

### 1.5 Identifiers and keywords

```text
ident        ::= ident_start ident_char*
ident_start  ::= ASCII letter | "_"
ident_char   ::= ASCII letter | ASCII digit | "_" | "-"
keyword      ::= "true" | "false" | "null"
```

- An identifier starts with an ASCII letter or `_` and continues with ASCII letters, digits, `_`, and `-`. So `fast-path`, `_private`, and `ib-disable` are identifiers. Non-ASCII letters are not identifier characters: `é` outside a string is `DRL0012`.
- `true`, `false`, and `null` are keywords: they are the boolean and null literals, never identifiers. Words such as `yes`, `no`, `on`, and `off` are ordinary identifiers.
- In a value, a `-` directly followed by an identifier, with nothing between them, is one word, such as `-inf`: a symbol ([section 2.4.1](#241-symbols)), which only the type `Inf` gives a meaning ([section 2.3.4](#234-infinity)). In a predicate, `-` before a name is unary minus, so `-limit` negates the field `limit`.
- Schema files give some other words a meaning in some positions ([section 4.12](#412-reserved-words)). Those words stay identifiers to the lexer.

### 1.6 Keys

```text
key  ::= ident | string | raw_string
```

A key is an identifier written bare, or any text written as a quoted or raw string. A key that is a keyword or is not an identifier must be quoted:

```text
"true": 1
"quoted key": 2
r"C:\path": 3
```

```text
true = 1         # DRL0013: expected a key, found a literal
```

A string with a hole cannot be a key (`DRL0004`, [section 1.11](#111-holes)).

### 1.7 Strings

#### 1.7.1 Quoted strings

```text
string   ::= '"' (string_char | escape | hole)* '"'
escape   ::= "\n" | "\t" | "\r" | '\"' | "\\" | "\$"
           | "\u{" hex hex? hex? hex? hex? hex? "}"
```

- A quoted string stays on one line. A newline or the end of input before the closing `"` is `DRL0015`.
- The escapes are `\n`, `\t`, `\r`, `\"`, `\\`, `\$`, and `\u{X}` with one to six hexadecimal digits naming a Unicode scalar value. Any other escape, a surrogate such as `\u{D800}`, or a value above `10FFFF` is `DRL0005`.
- `${` starts a hole ([section 1.11](#111-holes)); `\$` writes a literal `$`. A `$` not followed by `{` is literal.

```text
greeting = "line\nbreak \"quoted\" \u{e9}"
price = "cost \${5}"         # the text cost ${5}
```

#### 1.7.2 Raw strings

```text
raw_string  ::= "r" "#"* '"' (any character except LF)* '"' "#"*
```

- A raw string is `r`, zero or more `#`, and `"`. It ends at the first `"` followed by the same number of `#`. Its contents are taken as written: no escapes and no holes.
- A raw string stays on one line (`DRL0015` otherwise).
- `r` starts a raw string only when `"` or `#` follows it directly; otherwise `r` begins an identifier.

```text
pattern = r"^\d+\.\d+$"
quoted = r#"she said "hi""#
label = r"${not_a_hole}"
```

#### 1.7.3 Multi-line strings

```text
ml_string  ::= '"""' blank* LF line* indent '"""'
indent     ::= blank*
```

- The opening `"""` must be followed only by blanks before the end of its line (`DRL0010` otherwise).
- The string ends at the first line holding only blanks and `"""`. A `"""` after other text on a line does not close the string. No closing line before the end of input is `DRL0015`.
- The blanks before the closing `"""` are the indentation. It is removed from the start of every line, compared character by character. A line that holds only blanks may be shorter. Any other line that does not start with the indentation is `DRL0009`.
- The lines are joined with LF. The line holding the closing `"""` contributes nothing, so the value has no final newline. A CR before each LF is removed.
- Escapes and holes are read after the indentation is removed, as in quoted strings.

```text
script = """
    #!/bin/sh
    echo "starting"
      exec app --port ${PORT}
    """
```

The value of `script` is four lines, the last indented by two spaces, with a hole for `PORT`; it is a template ([section 2.8](#28-holes-and-templates)).

```text
text = """inline"""      # DRL0010
```

### 1.8 Numbers and quantities

#### 1.8.1 Literal words

```text
literal_word  ::= ("+" | "-")? digit word_char*
word_char     ::= ASCII letter | digit | "_" | "." | ":" | "+" | "-" | "/" | "%"
```

A token that starts with a digit, or with `+` or `-` directly followed by a digit, is a literal word. The lexer reads the longest such word, then classifies it as a quantity or a number. A word that is neither is `DRL0007`. Reading `:`, `/`, and `.` into the word means an unquoted address, date, or version is reported whole, with a hint to quote it ([section 2.6](#26-why-typed-text-is-written-as-strings)).

#### 1.8.2 Numbers

```text
number    ::= integer | decimal
integer   ::= sign? int_part
decimal   ::= sign? int_part ("." digits)? (("e" | "E") sign? digits)?
              (* at least one of the fraction and the exponent *)
int_part  ::= "0" | nonzero_digit digit*
sign      ::= "+" | "-"
digits    ::= digit+
```

- An integer is an optional sign and either `0` or digits without a leading zero. `007` is `DRL0007`; `-0` is valid.
- A decimal is an integer part followed by a fraction, an exponent, or both. `1.` and `.5` are not numbers; `1e05` is.
- `_` may separate digits, and only digits: `1_000_000` is valid, `_1`, `1_`, and `1__0` are `DRL0007`.
- There are no hexadecimal, octal, or binary forms, and no `NaN`. Infinity is the symbol `inf`, which a schema reads ([section 2.3.4](#234-infinity)).
- A number may have at most 4096 digits, counted after removing `_` and including the fraction and exponent digits (`DRL4002`). An exponent too large to store is `DRL0011`.

```text
zero = 0
negative = -42
big = 9_223_372_036_854_775_807
ratio = 0.25
scientific = 6.02e23
tiny = -1e-5
```

#### 1.8.3 Quantities

```text
quantity  ::= amount unit
amount    ::= "0" | nonzero_digit digit*        (* fits in 64 bits, unsigned *)
unit      ::= ASCII letter+ | "%"
```

- A quantity is an amount written directly before a unit, with no space: `30s`, `512MiB`, `500m`, `25%`.
- The amount is a non-negative integer without sign, leading zero, `_`, fraction, or exponent, at most 18446744073709551615. `1.5s`, `-30s`, `+30s`, `007s`, and `5m%` are `DRL0007`. `5 m` is two tokens.
- The unit is one or more ASCII letters, case-sensitive, or `%` alone.
- A quantity is checked as a quantity before it is checked as a number, so `1e5` is a decimal but `1e5s` is `DRL0007`.

What a unit means is decided by a type ([section 2.5](#25-quantities)).

### 1.9 Operators

These operator and punctuation tokens appear in schema files, and in data files only inside types and `where` clauses ([section 3.9](#39-types-in-a-document)), apart from the `=` that starts an entry's value ([section 3.2](#32-entries)). The lexer reads the longest one that matches.

```text
==>  ==  !=  =~  <=  >=  <  >  =  &&  ||  !  +  -  *  /  %  |  ?  @  .  (  )
```

- In a data file, an operator anywhere but a type or `where` clause is `DRL0012`, naming its first character, except the `=` of an entry and `@` directly followed by a name, which annotates a value ([section 2.10](#210-annotations)).
- A `-` or `+` directly followed by a digit starts a literal word even where operators are allowed, so `it -1` is `it` followed by the integer `-1`. Write binary operators with spaces: `it - 1`.
- `-` inside an identifier is part of it, so `a-b` is one identifier, not a subtraction.
- `.` ends an identifier, so `parent.port` is three tokens. Inside a literal word `.` is part of the number, so `1.5` is one decimal.

### 1.10 Punctuation

Both modes use `{`, `}`, `[`, `]`, `:`, and `,` as punctuation tokens.

### 1.11 Holes

```text
hole       ::= "${" blank* hole_body blank* "}"
hole_body  ::= hole_name | "root" "." path
hole_name  ::= ident ("." ident)*
```

- A hole is a value supplied after parsing ([section 2.8](#28-holes-and-templates)). `${NAME}` is an external hole, bound from outside the document. `${root.path}` is a reference hole, bound to the value at `path` in the same configuration; `path` uses the path grammar of [section 3.7](#38-paths).
- A hole name is one or more identifiers joined by `.`, such as `db.host`. Keyword-shaped segments are allowed.
- Blanks just inside the braces are ignored: `${ db.host }` is `${db.host}`.
- The hole ends at the first `}` on the same line that is not inside a quoted path segment, so `${root.server.route."/a}".port}` is one hole. No `}` before the end of the line is `DRL0014`.
- A hole name may not start with `root` or `parent`: `root.` starts a reference hole, and `parent` is kept for references relative to the hole. So `${root}` and `${parent.port}` are `DRL0006`.
- A body that is neither a hole name nor `root.` and a path is `DRL0006`, as in `${}`, `${1x}`, `${a b}`, and `${@port}`.
- A `$` not followed by `{` outside a string is `DRL0012`.

A hole may stand alone as a value or appear inside a quoted or multi-line string. Raw strings never contain holes.

```text
port = ${PORT}
host = ${db.host}
url = "http://${HOST}:${root.port}/v1"
```

```text
port = ${PORT         # DRL0014
port = ${1PORT}       # DRL0006
```

## 2. Values

This chapter defines the values a Darl document denotes. A document is parsed into a value tree ([Documents](#3-documents)); a schema may then read parts of it as more specific kinds ([Checking](#6-checking)).

### 2.1 Value kinds

Every value has exactly one kind. The syntax writes the first group directly. The typed kinds come only from a schema reading a string, a quantity, or a symbol, or from another format's native values, such as a TOML datetime.

| Kind      | Written as                     | Notes                                  |
|-----------|--------------------------------|----------------------------------------|
| Null      | `null`                         | a value, distinct from a missing key   |
| Bool      | `true`, `false`                | no other spellings                     |
| Int       | `8080`, `-42`, `1_000`         | any size, exact                        |
| Decimal   | `0.25`, `1.50`, `6.02e23`      | every written digit kept               |
| String    | `"text"`, `r"raw"`, `"""`      | text, always quoted                    |
| Symbol    | `dark`, `fast-path`            | a name from a fixed set, written bare  |
| Quantity  | `30s`, `512MiB`, `500m`, `25%` | amount and unit, meaning not yet fixed |
| List      | `[1, 2]`                       | ordered, items of any kinds            |
| Object    | `{ a = 1 }`, blocks             | ordered keys, each key once            |
| Hole      | `${NAME}`, `${root.path}`      | a value supplied later                 |
| Template  | `"http://${HOST}"`             | a string containing holes              |
| Annotated | `@Ref "MyBucket"`              | a value marked for its reader          |

| Typed kind | Read from                | Order               |
|------------|--------------------------|---------------------|
| Duration   | quantity or string       | by nanoseconds      |
| Size       | quantity or string       | by bytes            |
| Measure    | number, quantity, string | by base-unit value  |
| Date       | string                   | equality only       |
| Time       | string                   | equality only       |
| DateTime   | string                   | equality only       |
| IPv4       | string                   | equality only       |
| IPv6       | string                   | equality only       |
| CIDR       | string                   | equality only       |
| SemVer     | string                   | equality only       |
| Infinity   | symbol `inf` or `-inf`   | beyond every number |

A Measure is a value of a schema-defined quantity type, such as `K8sCpu` ([section 4.9](#49-quantity-types)). Schemas name the typed kinds as in [section 4.10](#410-builtin-types-and-the-prelude).

### 2.2 Null and booleans

`null` is a value. A key whose value is `null` is present; this differs from a key that is missing ([section 6.6](#66-optional-missing-and-null)). `true` and `false` are the only booleans.

```text
enabled = "yes"     # the string "yes"; bare `yes` is a symbol, not a boolean
nothing = null
```

### 2.3 Numbers

#### 2.3.1 Integers

An Int is an integer of any size. `123456789012345678901234567890` is stored exactly. The only bound is the digit limit of [section 1.8.2](#182-numbers).

#### 2.3.2 Decimals

A Decimal is a mantissa times a power of ten, kept exactly as written. `0.1` is exactly one tenth. `1.50` keeps its trailing zero, so it prints as `1.50`, not `1.5`. In comparisons only the numeric value counts, so `1.50 == 1.5` holds ([section 5.6](#56-comparison)).

#### 2.3.3 No rounding

There is no binary floating-point kind. No step of parsing, checking, or predicate evaluation rounds a number. An operation that cannot be done exactly is an error rather than an approximation ([section 5.7](#57-arithmetic)).

#### 2.3.4 Infinity

Configurations use infinity for "no limit". It is written as the symbol `inf`, or `-inf` for negative infinity, and like every symbol it means nothing until a schema reads it: a field of type `Inf` reads `inf` and `-inf` as infinities, usually as `Decimal | Inf`. Elsewhere `inf` stays a symbol, so an enum may have a member named `inf`, and a field typed `Int` or `Decimal` rejects it (`DRL2002`). A schema that does not name `Inf` keeps every number finite. As with every number, the quoted `"inf"` is a string, never infinity.

Infinity is a kind of its own, not an Int or a Decimal. In predicates it is the name `inf` ([section 5.4.2](#542-names)), and it orders below or above every number ([section 5.6](#56-comparison)).

There is no NaN. It is neither ordered nor equal to itself, so no `where` clause could say anything about it.

```text
max_grad_norm = inf         # +∞ where the type is `Decimal | Inf`
floor = -inf
label = "inf"               # always a string
```

### 2.4 Strings

A String is a sequence of Unicode scalar values, always written in quotes: a quoted string, a raw string, or a multi-line string ([section 1.7](#1-lexical-structure)). It is free text.

```text
title = "Dark mode"       # a string
country = "NO"            # a string, never a boolean
```

#### 2.4.1 Symbols

A Symbol is a bare identifier in a value position: a name from a fixed set, such as a mode or a theme. `dark` and `"dark"` are different kinds: the first is a symbol, the second a string.

```text
theme = dark              # a symbol
modes = [fast, safe]      # a list of symbols
```

- An enum accepts a symbol by its name ([section 4.8.5](#485-enums)), and `Ident` accepts any symbol, since a symbol is identifier-shaped. `String` rejects one (`DRL2002`), with the quoted form suggested, so free text is always quoted.
- An enum also accepts a string with a member's name, since JSON, YAML, TOML, and KDL have no symbols; the checked value is the symbol.
- In a predicate a bare word is a name, so a symbol is compared with a string literal: a symbol equals the string that spells it, and `mode == "fast"` holds when `mode` is the symbol `fast` ([section 5.6](#56-comparison)).
- In plain JSON a symbol is a string. A field whose type is inferred cannot take a symbol default, since one name does not say which others are allowed (`DRL0024`, [section 4.5](#45-type-inference)): write the enum, as in `mode: enum { fast, safe } = fast`.
- `true`, `false`, and `null` are keywords, not symbols; a symbol with one of these names cannot be written.
- A symbol may start with `-`, such as `-inf`; only `Inf` reads such a symbol ([section 2.3.4](#234-infinity)), and every other type rejects it.

### 2.5 Quantities

A Quantity is an amount and a unit written together, such as `500m` ([section 1.8.3](#183-quantities)). The parser keeps the amount and the unit text and gives them no meaning. The type of the position a quantity is checked against decides what it means:

| Written | Type        | Meaning     |
|---------|-------------|-------------|
| `500m`  | `Duration`  | 500 minutes |
| `500m`  | `K8sCpu`    | 0.5 cores   |
| `1Gi`   | `K8sMemory` | 2^30 bytes  |
| `25%`   | `Percent`   | one quarter |

Two families of units have a meaning in every schema:

| Family   | Units                                        |
|----------|----------------------------------------------|
| Duration | `ns`, `us`, `ms`, `s`, `m`, `h`, `d`         |
| Size     | `B`, `kB`, `MB`, `GB`, `TB` (powers of 1000) |
|          | `KiB`, `MiB`, `GiB`, `TiB` (powers of 1024)  |

These are the default units. Where a quantity needs a meaning and nothing decides one, a duration unit is read as a duration, then a size unit as a size; any other unit has no default meaning. So `500m` defaults to 500 minutes. The default units apply to fields whose type comes from a quantity default ([section 4.5](#45-type-inference)) and to predicate literals compared with nothing that decides ([section 5.8](#58-quantity-literals)).

A Duration or Size keeps the amount and unit it was written with, so `90s` stays `90s`; it is ordered by its exact value in nanoseconds or bytes.

### 2.6 Why typed text is written as strings

Addresses, CIDR ranges, versions, dates, times, URLs, and paths have no literal form. They are written as strings, and a schema reads each string with the grammar of its type ([section 2.7](#27-grammars-of-typed-kinds)). A string read this way is checked as strictly as a dedicated literal would be.

```text
host = "10.0.0.1"
version = "1.4.0"
day = "2026-11-28"
```

Unquoted, these are errors. A literal word absorbs `.`, `:`, and `/` so that the whole text is reported:

```text
host = 10.0.0.1           # DRL0007: quote it if it is text
day = 2026-11-28          # DRL0007
at = 12:30:00             # DRL0007
host = fe80::1            # DRL0013: expected a newline or `,`, found `:`
cert = /etc/ssl/api.pem   # DRL0012: unexpected character `/`
url = https://example.com # DRL0012
```

Keeping one literal form per kind means parsing never depends on a schema, and new types never add syntax.

### 2.7 Grammars of typed kinds

A schema reads a string as a typed kind with the grammar below. The same grammar is used for strings from every format. Text the grammar does not accept is `DRL2007` ([section 6.4](#64-guided-readings)).

| Kind       | Grammar                                                                |
|------------|------------------------------------------------------------------------|
| `Duration` | a quantity with a duration unit: `30s`                                 |
| `Size`     | a quantity with a size unit: `512MiB`                                  |
| `Date`     | `YYYY-MM-DD`, a day that exists in the Gregorian calendar              |
| `Time`     | `hh:mm:ss` with an optional `.` and fraction digits; no leap second    |
| `DateTime` | date, `T`, time, then optionally `Z`, `-00:00`, or `+hh:mm`/`-hh:mm`   |
| `IPv4`     | four decimal octets joined by `.`, without leading zeros               |
| `IPv6`     | an IPv6 address in text form, such as `fe80::1` or `::ffff:1.2.3.4`    |
| `CIDR`     | an IPv4 or IPv6 address, `/`, and a prefix length that fits the family |
| `SemVer`   | a Semantic Versioning 2.0.0 version, without a leading `v`             |

- A Date, Time, or DateTime keeps every fraction digit as written, so `.500` and `.5` stay distinct. A DateTime without an offset is a local datetime. `Z`, `+00:00`, and `-00:00` are kept apart.
- `T` and `Z` must be upper case, and a space cannot replace `T`.
- An offset must be less than 24 hours.
- A CIDR value keeps its address as written; bits beyond the prefix need not be zero.

```text
day = "2026-02-29"                       # not a Date: 2026 is not a leap year
at = "2026-11-28T12:30:00.500-00:00"     # a DateTime
net = "10.0.0.0/8"                       # a CIDR
version = "2.0.0-rc.1"                   # a SemVer
```

### 2.8 Holes and templates

#### 2.8.1 Holes

A Hole is a value that is not in the document. It has one of two forms ([section 1.11](#111-holes)):

| Form           | Bound by                                                |
|----------------|---------------------------------------------------------|
| `${NAME}`      | a value supplied from outside the document, by name     |
| `${root.path}` | the value at another location in the same configuration |

A hole may appear anywhere a value may: as an entry value, a list item, or a value in an inline object. A hole is never a key or part of a dotted path (`DRL0004`), because paths and closed records need fixed keys.

```text
port = ${PORT}
replicas = [${root.port}, ${REPLICAS}]
${KEY}: 1                # DRL0004
route."/${ID}" {}        # DRL0004
```

#### 2.8.2 Templates

A quoted or multi-line string that contains at least one hole is a Template: a sequence of text parts and holes. A string whose only holes were escaped with `\$` is a plain String. When every hole of a template is bound to a scalar, the template becomes a String ([section 6.8](#68-hole-binding)).

```text
url = "http://${HOST}:${root.server.port}/v1"
```

#### 2.8.3 Holes in other formats

JSON, TOML, YAML, and KDL have no hole syntax. A tool may read their strings in template mode, where `${NAME}` and `${root.path}` are holes and `$$` is a literal `$`. Template mode and its error codes are defined by the tools that read those formats, such as the reference implementation's [format readers](../crates/bridges/README.md).

### 2.9 Lists and objects

- A List is an ordered sequence of values. Its items may be of different kinds. A list is written in brackets ([section 3.5](#35-lists)).
- An Object is an ordered map from string keys to values. Each key appears once, and the order is the order in which keys first appear in the source. Objects are written as inline objects or as blocks ([section 3.3](#33-blocks)).

### 2.10 Annotations

A value may carry an annotation: `@` and a name, written directly before the value, as in `@Ref "MyBucket"`. An annotation is meant for the program that reads the configuration, such as a deployment tool that replaces `@Ref "MyBucket"` with the name of the resource `MyBucket`. Darl keeps annotations and checks their shape, but never interprets them. Tools reading other formats read YAML tags such as `!Ref` and KDL type annotations such as `(Ref)` as annotations.

- An annotated value is a kind of its own: a name and the value it marks. `@Ref "MyBucket"` is not the string `"MyBucket"`.
- Any value may be annotated: a scalar, a list, an inline object, or a hole. A value has at most one annotation: `@A @B 1` is `DRL0013`. A block cannot be annotated; write it as an inline object.
- The name is an identifier, written directly after `@`; `@ Ref` is `DRL0012`.
- A schema accepts an annotated value only where its type is annotated with the same name, as in `bucket: String | @Ref String` ([section 4.8.9](#489-annotated-types)), or is `Any`.
- Two annotated values are equal when their names and their values are equal; they have no order. Predicates have no syntax for annotations, so a predicate compares an annotated value only with another value from the configuration.
- Paths pass through annotations: in `joined = @Join [",", ["a", "b"]]`, the path `joined[1][0]` is `"a"`.

```text
bucket = @Ref "MyBucket"
name = @Sub "${Env}-logs"
joined = @Join [",", ["a", "b"]]
```

These annotations, which mark values for the program reading the configuration, are different from the field annotation `@env` in schemas, which tells a checking tool where to read a value ([section 4.11](#411-environment-variables)).

## 3. Documents

This chapter defines the structure of a Darl data file and the value tree it denotes. Tokens are those of [Lexical structure](#1-lexical-structure); the values are those of [Values](#2-values).

### 3.1 Document structure

```text
document  ::= NL* directive? (items | value NL*) EOF
items     ::= NL* (item (sep NL* item)* sep?)? NL*
item      ::= entry | block
entry     ::= key_path "=" value
block     ::= ident ("." key)* "{" items "}"
key_path  ::= key ("." key)*
key       ::= ident | string | raw_string
sep       ::= "," | NL                       (* optional after a block *)
value     ::= annotation? (scalar | list | object)
annotation ::= "@" ident                        (* no blank after `@` *)
scalar    ::= number | quantity | string | raw_string | ml_string | template
            | hole | symbol | "true" | "false" | "null"
symbol    ::= "-"? ident                     (* a keyword is not a symbol *)
list      ::= "[" NL* (value (("," | NL) NL* value)* ("," | NL)?)? NL* "]"
object    ::= "{" items "}"                  (* entries only, no blocks *)
```

`NL` is the newline token and `EOF` the end of input. A document denotes one value, the root. A document of items denotes an object: the items are its members, and an empty document is the empty object. A document may instead hold a single value of any kind, such as a list of records; it is a value when its first token cannot start an item (`[`, `{`, a number, a quantity, a hole, `true`, `false`, or `null`), or when it is a lone word or string with nothing after it but newlines. Nothing may follow a root value (`DRL0013`). A first token followed by `=` or `:` always starts an entry.

```text
#:schema ./users.schema.darl

[
  { id = 1, name = "alice" }
  { id = 2, name = "bob" }
]
```

The syntax accepts any root; a schema decides which roots conform ([section 6.1](#61-conformance)).

```text
#:schema ./server.schema.darl

name = "api-gateway"
version = "1.4.0"

server.api {
  host = "0.0.0.0"
  port = 8080
  timeout = 30s

  route."/users" {
    handler = "users"
    methods = ["GET", "POST"]
    limits = { rps = 100, burst = 20 }
  }
  route."/health" { handler = "ok" }
}
```

#### 3.1.1 Line breaks

A newline separates items, so most documents need no commas. It does not end an item that cannot end yet: the next line continues it when the line ends inside parentheses, after a binary operator, `where`, `:`, `=`, or `|`, or when the next line starts with a binary operator other than `-` and `+`, `=`, `|`, or `where` not followed by `=` or `:`. Within `[...]` and `{...}`, newlines separate list items and members as usual.

```text
port: Int where 1 <= it &&
  it <= 65535                # continues after `&&`
type Mode =
  enum { fast, safe }        # continues after `=`
type Id = Int
  | String                   # continues before `|`
where = true                 # a key named where: `where` before `=` is a key
```

A new line starts a new item wherever the previous one can end, so a missing separator is still found where it is missing.

### 3.2 Entries

An entry `key = value` adds the member `key` with that value to the enclosing object. A line ending in `=` continues on the next ([section 3.1.1](#311-line-breaks)), so a long value may start there. A dotted key `a.b.c = value` places the value at that path, creating the objects on the way as in [section 3.3.3](#333-merging-paths); a key that contains `.` is quoted.

```text
port = 8080
"quoted key" = 1
server.port = 8080          # { "server": { "port": 8080 } }
"app.io/name" = "web"       # one key, quoted because of the dot
```

```text
banner =
  """
  Welcome.
  """                    # the value starts on the next line
```

### 3.3 Blocks

#### 3.3.1 Blocks

A block `name { items }` adds the member `name` whose value is the object its items denote. It is the same as the entry `name = { items }`, except that a block body may itself contain blocks. The name of a block is an identifier; a quoted name is read as a key and needs `=` (`DRL0013`). The `{` must be on the same line as the name and path.

```text
logging {
  level = "info"
}
```

denotes the same value as `logging = { level = info }`.

#### 3.3.2 Dotted block heads

A block's head may be a path: its name, then `.` and a key, any number of times. Each key after a dot is an identifier or a string, and `server.api {` is the same as `server."api" {`. A block headed `name.k1. ... .kn` places its body at that path: each key adds one level of object nesting. A path has no whitespace around its dots: `server .api {`, `server. api {`, and the space-separated `route "/users" {` are all `DRL0013`. The same holds for dotted keys.

```text
resource.aws_instance.web { ami = "ami-123" }
```

denotes

```json
{ "resource": { "aws_instance": { "web": { "ami": "ami-123" } } } }
```

#### 3.3.3 Merging paths

Blocks and entries whose paths share a prefix merge. The objects a path creates on the way are label groups: a label group may be extended only by further dotted blocks and dotted entries through it, and each adds its body or value under its own keys. Groups merge at every level, so items sharing the first keys share those objects. A block or plain entry with a group's name is a duplicate key (`DRL0002`), so `server.port = 80` and `server { host = "a" }` cannot both appear; write `server.host = "a"` instead.

```text
resource.aws_instance.web { ami = "ami-123" }
resource.aws_instance.db { ami = "ami-456" }
resource.s3_bucket.logs {}
```

denotes

```json
{
  "resource": {
    "aws_instance": { "web": { "ami": "ami-123" }, "db": { "ami": "ami-456" } },
    "s3_bucket": { "logs": {} }
  }
}
```

A member keeps the position where its key first appears. A label group is not a value that any source wrote; it exists to hold the items whose paths run through it.

#### 3.3.4 Where blocks may appear

Blocks may appear at the top of a document and inside block bodies. An inline object holds entries only: a block inside one is `DRL0001`.

```text
limits = { inner { a = 1 } }   # DRL0001
```

### 3.4 Separators

- Items are separated by a comma or a newline. Any number of blank lines may follow a separator. A trailing separator before `}` or the end of input is allowed.
- A block ends at its `}`, so it needs no separator before the next item: `a { b = 1 } c = 2` is valid. After an entry, even one whose value is an inline object, a separator is required.
- Two separators with no item between them are an error unless the second is a newline: `a = 1,,b = 2` is `DRL0013`.

```text
a = 1, b = 2,
c = 3
```

```text
a = 1 b = 2                 # DRL0013: expected a newline or `,`
greeting = hello world      # DRL0013: free text must be quoted
```

The same rules apply between the items of a block body and of an inline object, so newlines may separate the entries of an inline object.

### 3.5 Lists

A list holds values separated by commas or newlines, with an optional trailing separator. Newlines are allowed after `[`, between items, and before `]`. A newline cannot come between an item and the comma that follows it.

```text
methods = [
  GET
  POST,
]
sinks = [
  { kind = file, path = "/var/log/app.log" }
  { kind = stdout }
]
```

```text
xs = [1 2]                 # DRL0013: expected `,`, a newline, or `]`
```

Items may be of any kind, including lists and inline objects. Repeated items of a configuration are written as a list of objects, not as repeated blocks.

### 3.6 Inline objects

An inline object `{ items }` is an object value written in place. It holds entries separated as in [section 3.4](#34-separators), and no blocks.

```text
limits = { rps = 100, burst = 20 }
inline = { nested = { deep = [1, [2, 3]] } }, after = 1
```

### 3.7 Duplicate keys

Each key appears at most once in an object. Every other repetition is `DRL0002`, reported at the later occurrence:

1. Two entries with the same key: `port = 8080` then `port = 9090`.
2. Two blocks with the same name: `server {}` then `server {}`.
3. Two items with the same path: `route.a {}` then `route.a {}`, or `server.port = 80` then `server.port = 81`.
4. An entry and a dotted item through the same name, in either order: `route = 1` then `route.a {}`.
5. A block and a dotted item through the same name, in either order: `server {}` then `server.port = 80`.

Keys compare exactly, as strings: `port` and `"port"` are the same key.

### 3.8 Paths

A path names one location in a value tree. Diagnostics, `${root.path}` holes, and predicate references use paths. Paths are defined on the tree after blocks are desugared, so a dotted block head is written the way its path is: `route."/users"` inside `server.api` is at `server.api.route."/users"`.

```text
path         ::= path_key ("." path_key | "[" index "]")*
path_key     ::= ident | '"' (path_char | '\"' | "\\")* '"'
index        ::= "0" | nonzero_digit digit*
```

- A path starts with a key. A key is an identifier or a quoted string. Inside quotes only `\"` and `\\` are escapes.
- `[n]` selects the list item at zero-based index `n`, written without leading zeros.
- A path passes through an annotation to the value it marks ([section 2.10](#210-annotations)).
- No blanks are allowed inside a path.
- The canonical form quotes a key only when it is not an identifier or is one of `true`, `false`, `null`.

```text
server.api.route."/users".methods[0]
a."b c"."say \"hi\""[3].d-e
```

```text
.a      a.      a..b      [0]      a[01]      a[]      a.1b     # not paths
```

### 3.9 Types in a document

A data file may write types for itself: `type` declarations, and entries with a type. They form the document's inline schema ([section 6.13](#613-a-documents-own-types)).

```text
item        ::= entry | typed_entry | block | type_decl    (* type_decl at the top only *)
typed_entry ::= key ":" type "=" value ("where" expr)?
type_decl   ::= "type" Name "=" type ("where" expr)?
```

```text
#:darl 0.1

type Port = Int where 1 <= it <= 65535

name = "api"                          # untyped, as always
port: Port = 8080
server {
  workers: Int = 8 where 1 <= it <= 64
  mode: enum { fast, safe } = "fast"
}
```

- `type` and `where` are as in schemas ([Schemas](#4-schemas), [Predicates](#5-predicates)); a `where` clause may name siblings.
- An entry is typed when its key is followed by `:`, which always starts a type, as in schemas; `=` always starts a value. So `mode = fast` is the symbol `fast`, and `mode: Mode = fast` is a typed entry. A typed entry needs its value: `mode: Mode` alone is `DRL0013`.
- `type` followed by a name and `=` is a declaration; `type` followed by anything else is a key, so `type = "x"` and `type x { ... }` mean what they always did. A declaration inside a block is `DRL0018`.
- A typed entry inside a list is `DRL0029`, since a list's items have no keys to attach a type to; write the list's type on its entry instead, as `ports: [Int] = [80, 443]`.
- A typed entry inside a typed entry's value is `DRL0030`, since the outer type already describes the value.
- The value of a typed entry is ordinary data: the document's value tree is the same with or without the types.

### 3.10 Limits

| Limit                | Value | Code      | Counts                                 |
|----------------------|-------|-----------|----------------------------------------|
| nesting depth        | 128   | `DRL4001` | each `{` and `[`, and each block level |
| digits in one number | 4096  | `DRL4002` | digits after removing `_`              |
| amount of a quantity | 2^64  | `DRL0007` | the amount must be less than this      |

A block headed by a path of `n + 1` keys counts `n + 1` levels, one per key. The nesting error points at the bracket that crosses the limit. Schemas use the same nesting limit for nested types and predicate expressions.

```text
a = [[[ ... ]]]            # 129 nested lists: DRL4001
```

## 4. Schemas

A schema describes the configurations it accepts. This chapter defines the schema language: its declarations, fields, and type expressions. The predicates in `where` clauses are defined in [Predicates](#5-predicates), and what it means for a value to conform in [Checking](#6-checking).

### 4.1 Schema files

A schema file is Darl text in which operator tokens are used throughout ([section 1.9](#19-operators)). Comments, strings, numbers, quantities, and separators are as in data files. A schema file has no `#:schema` directive (`DRL0013`).

The top level of a schema is a record: the record a configuration must match unless the check names another type for the whole document ([section 6.1](#61-conformance)). It may also hold `type` and `def` declarations, in any order. A type may be used before it is declared.

```text
type Port = Int where 1 <= it <= 65535
type Method = enum { GET, POST, PUT, DELETE }

server {
  host: IPv4 | String
  port: Port
  tls: Bool = false
  cert: String? where tls ==> present(it)
  timeout: Duration where it > 0s
  route: {[String]: Route}
  limits? { rps: Int, ... }
}

type Route = {
  handler: Ident
  methods: [Method] where len(it) >= 1
}
```

### 4.2 Grammar

```text
schema       ::= record_items EOF
record_items ::= NL* (record_item (sep NL* record_item)* sep?)? NL*
record_item  ::= version | import | type_decl | def_decl | field | record_block
               | rest
               | env_prefix
version      ::= "version" string                            (* top level only *)
import       ::= "import" string                             (* top level only *)
type_decl    ::= "type" ident "=" type ("where" expr)?        (* top level only *)
def_decl     ::= "def" ident "(" (ident ("," ident)*)? ")" "=" expr (* top level only *)
field        ::= key ":" type env? ("=" value)? ("where" expr)?
               | key "=" value ("where" expr)?
                 (* type inferred from the default *)
env          ::= "@" "env" "(" string ")"
record_block ::= key "?"? "{" record_items "}"
rest         ::= "..." (":" type)?
env_prefix   ::= "env_prefix" string
type         ::= postfix ("|" postfix)*
postfix      ::= annotation? primary "?"*
primary      ::= builtin | ident | "Quantity" "units" units | "enum" "{" members "}"
               | "[" type "]" | "{" "[" type "]" ":" type "}" | "{" record_items "}"
               | "(" type ")"
units        ::= "{" NL* (unit "=" number ("," | NL)? NL*)* "}"
unit         ::= ident | string
members      ::= NL* ((ident | string) ("," | NL)? NL*)*
```

- `key` is as in data files: an identifier, a quoted string, or a raw string. `value` is a Darl data value ([section 3.1](#31-document-structure)). `expr` is a predicate ([Predicates](#5-predicates)); it ends at the end of its line.
- `sep` is a comma or a newline. As in documents, no separator is needed after an item whose last token is `}`, such as a record block or a field whose type is an inline record. `x: Int? y: Int` needs a separator, since it ends in `?`.
- The parts of a field come in the order shown: type, `@env`, default, `where`. `port: Int where it > 5 = 3` is `DRL0013`.
- `annotation` is as in data files. Before a type it annotates the type ([section 4.8.9](#489-annotated-types)); after a field's type, `@env(...)` is a field annotation ([section 4.11](#411-environment-variables)). Position alone tells them apart.

### 4.3 Declarations

#### 4.3.1 Type declarations

`type Name = T` declares the named type `Name`. A `where` clause after the type refines it ([section 4.8.7](#487-refinements)). Each name is declared once (`DRL0002`), and a builtin type cannot be redeclared (`DRL0016`). A schema's own declaration takes precedence over a prelude type of the same name ([section 4.10.2](#4102-the-prelude)).

```text
type Port = Int where 1 <= it <= 65535
type Int = String                  # DRL0016
```

Named types may refer to each other and to themselves through a list, a map, or a record, which consume a value. A type that reaches itself through names, unions, optionals, and refinements alone is `DRL2102`.

```text
type Tree = { value: Int, children: [Tree] }      # valid
type A = B
type B = A                                         # DRL2102
```

#### 4.3.2 Definitions

`def name(a, b) = expr` defines a name for an expression that predicates use like a function, so a constraint written once is reused wherever it applies. A definition is a mathematical one, not a program: it has no state, no steps, and no recursion, and a call stands for its body.

```text
def even(n) = n % 2 == 0
def fits(part, whole) = part > 0 && whole % part == 0

hidden_size: Int where even(it)
num_heads: Int where fits(it, hidden_size)
```

- The body is a predicate expression ([Predicates](#5-predicates)). It reads its parameters by name, quantifier items, literals, `inf`, and other definitions. It cannot read `it`, `parent`, `root`, or fields, which mean different things at each call: pass them as arguments instead (`DRL2112`).
- A call such as `fits(it, hidden_size)` means the body with each parameter replaced by its argument. A parameter followed by a path, as in `r.timeout`, reads into its argument, which must then be a name or a path: an argument such as `it` or `len(xs)` has no path to extend (`DRL2112`).
- A definition with no parameters names a constant expression: `def max_port() = 65535`.
- A call needs one argument per parameter (`DRL0020`). A name that is neither a builtin function nor a definition is `DRL0019`.
- Definitions may use other definitions, but never themselves, directly or through others (`DRL2113`), so every call ends. A name is defined once (`DRL0002`), and the names of the builtin functions, such as `len`, cannot be defined (`DRL0016`).
- Imports share definitions as they share types ([section 4.3.4](#434-imports)).

#### 4.3.3 Where declarations go

`import`, `type`, and `def` declarations go only at the top level. Inside a record they are `DRL0018`. The words `type` and `def` start a declaration only when an identifier follows them, and `import` only when a string follows it, so they remain usable as field names:

```text
type: String               # a field named type
def: Bool                  # a field named def
import: Bool               # a field named import
x { type Inner = Int }     # DRL0018
```

#### 4.3.4 Imports

`import "path"` makes the types and definitions of another schema file usable in this one. The path is relative to the importing file.

```text
# app.schema.darl
import "./lib/net.schema.darl"

server {
  port: Port               # declared in lib/net.schema.darl
}
```

- An imported file declares only types and definitions, and may import others. A field, record block, rest clause, or `env_prefix` at its top level is `DRL2105`.
- Imports are transitive: a schema can use everything the files it imports declare, and everything those import. There is one namespace for every linked file: a type or definition name declared in two of them, or in an imported file and the importing schema, is `DRL2106`.
- A file imported along several paths is linked once.
- Imports that lead back to a file on the way to them are `DRL2107`.
- A diagnostic about an imported declaration points into the file that declares it.

Data files do not import; they name their schema with `#:schema`, and that schema's imports apply.

#### 4.3.5 Schema versions

`version "1.2.0"` declares the schema's own version, a SemVer version written as a string. A schema has at most one (`DRL0002`), at its top level; a string that is not a SemVer version is `DRL0031`. The version does not change what the schema accepts: a comparison of two versions of a schema reads it to decide whether a breaking change is allowed ([section 7.4](#74-schema-versions)). An imported file may declare a version; it applies to that file alone.

### 4.4 Fields

#### 4.4.1 Required fields

`name: T` declares a field the configuration must contain, with a value of type `T`. A field name is a key: an identifier or a quoted string. Each name appears once per record (`DRL0002`).

```text
port: Port
"max-connections": Int
```

#### 4.4.2 Optional fields

A field whose type, as written in the field, ends in `?` is optional: the key may be missing. `?` does not admit `null`; a field that may hold `null` needs `Null` in its type ([section 6.6](#66-optional-missing-and-null)). `T??` means the same as `T?`.

Only a `?` on the field's whole type makes the key optional. A `?` on one union alternative, as in `x: Int | String?`, or inside a named type, as in `type O = Int?` used as `x: O`, leaves the key required (`DRL2003` when it is missing).

```text
cert: String?
nullable: (Int | Null)?
```

#### 4.4.3 Defaults

`= value` gives a field a default, written as a Darl data value. When the key is missing, the default is inserted in its place before anything else is checked ([section 6.2](#62-elaboration-order)). A default that does not fit the field's type, refinements included, is `DRL2110`, found when the schema is validated. The field's own `where` clause may read sibling fields, so it is checked with each configuration the default is inserted into. A default holding a hole is checked once the hole is bound.

```text
tls: Bool = false
port: Int @env("PORT") = 8080
retries: Int = 3 where it >= 0
```

A field cannot be both optional and defaulted: `T? = v` is `DRL0017`.

```text
x: Int? = 1                # DRL0017
```

#### 4.4.4 Field predicates

`where expr` after a field is a field predicate. It may read the field's value as `it`, sibling fields by name, and other locations through `parent` and `root` ([section 5.4](#54-references)). Field predicates are evaluated after the whole configuration has been checked for types ([section 6.9](#69-predicates)).

### 4.5 Type inference

A field may leave out its type, written `name = value`, and its type is inferred from the default. A `where` clause may follow.

Inference is local: a field's type comes from its own default alone, with no unification and nothing inferred from other fields or from how the field is used. It gives a type only where the literal fixes one, so it never infers an enum, a union, an optional, a map, a named type, or a refinement; those are written.

| Default              | Type                                              |
|----------------------|---------------------------------------------------|
| `true`, `false`      | `Bool`                                            |
| integer              | `Int`                                             |
| decimal              | `Decimal`                                         |
| string               | `String`                                          |
| quantity             | `Duration`, else `Size`, else `Quantity`          |
| non-empty list       | a list of the items' type, which must be the same |
| inline object        | a record of the members' types, each required     |

A quantity default is read with the default units ([section 2.5](#25-quantities)), so `timeout = 30s` is a `Duration` and `cpu = 500m` is a `Duration` of 500 minutes. Write the type for any other reading: `cpu: K8sCpu = 500m`.

```text
retries = 3 where it >= 0
timeout = 30s
tags = ["a", "b"]
limits = { rps = 10 }
```

A default with no single type is `DRL0024`: a symbol, an empty list, `null`, a list whose items have different types, or a hole or template.

```text
tags = []                  # DRL0024: an empty list has no element type
nothing = null             # DRL0024
mode = fast                # DRL0024: write mode: enum { fast, safe } = fast
```

### 4.6 Closed records and rest clauses

A record lists every key a value may contain. A key the record does not list is `DRL2004`, with the closest listed key suggested when one is near ([section 6.5](#65-closed-records)).

A rest clause opens a record. `...` allows other keys of any type; `...: T` allows other keys whose values have type `T`. A record has at most one rest clause (`DRL0002`).

```text
server {
  port: Port
  ...: String              # other keys allowed, but they must be strings
}
```

### 4.7 Record blocks

`name { items }` declares a field whose type is the record of those items. It is the same as `name: { items }`. `name? { items }` declares an optional record field. A record block has no default, `@env`, or `where` clause; write `name: { items } = value` or `name: { items } where expr` for those.

```text
limits? { rps: Int, ... }
database {
  host: String
  port: Port = 5432
}
```

A record body may hold fields, nested record blocks, a rest clause, and an `env_prefix`.

### 4.8 Type expressions

#### 4.8.1 Builtin and named types

A type name is a builtin type ([section 4.10](#410-builtin-types-and-the-prelude)), a type declared with `type`, or a prelude type. A name that is none of these is `DRL2101`, with the closest known name suggested.

#### 4.8.2 Lists

`[T]` is a list whose every item has type `T`.

```text
methods: [Method]
```

#### 4.8.3 Maps

`{[K]: V}` is an object whose keys have type `K` and whose values have type `V`. The `[` right after `{` tells a map from a record. Each key is checked as a string against `K`, so `K` must be `String`, `Ident`, an enum, a refinement or union of these, or a name for one; any other key type is `DRL2109`.

```text
type RoutePath = String where len(it) > 0

server {
  route: {[RoutePath]: Route}
}
```

Dotted block heads desugar to nested objects ([section 3.3.2](#332-dotted-block-heads)), so the keys after the name are typed as maps. There is no separate schema construct for them.

#### 4.8.4 Unions

`A | B | C` accepts a value that fits any alternative. The first alternative that fits gives the value its reading ([section 6.10](#610-unions)).

```text
host: IPv4 | String
```

#### 4.8.5 Enums

`enum { A, B }` accepts a symbol that is one of the listed members, such as `mode: A`, or a string spelling one, such as `"A"` from a format without symbols; either way the checked value is the symbol ([section 2.4.1](#241-symbols)). Members are identifiers, or strings for text that is not one, such as `enum { "1080p", "720p" }`; a member that is no identifier can only be matched by a string. Members are separated by commas or newlines (`enum { a b }` is `DRL0013`); a member listed twice is `DRL0002`. A symbol or string that is no member is `DRL2005`, with the closest member suggested.

```text
type Method = enum { GET, POST, PUT, DELETE }
```

#### 4.8.6 Optional types

`T?` is an optional type ([section 4.4.2](#442-optional-fields)). `?` binds tighter than `|`, so `Int | String?` is `Int | (String?)`; write `(Int | String)?` to make the whole union optional.

#### 4.8.7 Refinements

The `where` clause of a `type` declaration refines its type: `type Port = Int where 1 <= it <= 65535` accepts the integers for which the predicate holds. A refinement may read only `it`; any other name is `DRL2103`, since a type does not know where it is used. A refinement is part of the type: inside a union, an alternative whose refinement fails does not fit.

```text
type Even = Int where it % 2 == 0        # valid
type R = Int where it < y                # DRL2103: names something other than it
```

Only a whole declaration carries a refinement; a `where` inside a type expression, such as `(Int where it > 0)`, is not part of the grammar.

#### 4.8.8 Parentheses

`(T)` is `T`. Parentheses group union alternatives under `?` and inside other types.

#### 4.8.9 Annotated types

`@Name T` accepts a value annotated `@Name` whose value is a `T` ([section 2.10](#210-annotations)), and nothing else: an unannotated value, or one annotated with another name, is `DRL2002`. An annotation binds tighter than `|` and looser than `?`, so `@Ref String | Int` is `(@Ref String) | Int`, and `@Ref String?` is an optional `@Ref String`. To annotate a union, use parentheses: `@Ref (String | Int)`.

```text
bucket: String | @Ref String       # "logs" or @Ref "MyBucket"
zones: @GetAZs String              # @GetAZs ""
```

### 4.9 Quantity types

`Quantity units { u1 = f1, ... }` declares a quantity type with its own units. Each unit is an identifier of ASCII letters, `%`, or `""`, and each factor is a positive integer or decimal: the exact value of one unit in the base unit. The unit `""` lets a bare number stand for that many base units.

```text
type K8sCpu = Quantity units { "" = 1, m = 0.001 }
```

- Units are separated by commas or newlines, as enum members are. A unit that is neither letters, `%`, nor `""` is `DRL0021`. A factor that is not a positive number is `DRL0022`. A unit listed twice is `DRL0002`.
- A value of a quantity type is a number, a quantity, or a string holding either, as JSON and YAML write them: `2`, `500m`, and `"500m"` are all `K8sCpu` values. A number is read with the unit `""`, and a quantity with its own unit; a unit the type does not list is `DRL2002`.
- The value keeps its written form and gains its exact value in the base unit, the amount times the factor. Predicates compare quantity values by that exact value ([section 5.8](#58-quantity-literals)).
- `Quantity` without `units` accepts any quantity, or a string holding one, and keeps it as written. It does not accept a bare number.

### 4.10 Builtin types and the prelude

#### 4.10.1 Builtin types

| Type       | Accepts                                                                |
|------------|------------------------------------------------------------------------|
| `Any`      | every value, including `null`                                          |
| `Bool`     | `true` or `false`                                                      |
| `Int`      | an integer                                                             |
| `Decimal`  | a decimal or an integer                                                |
| `Inf`      | the symbol `inf` or `-inf`, as infinity; never a string                |
| `String`   | a string; never a number                                               |
| `Ident`    | a symbol, or a string with identifier shape                            |
| `Null`     | `null`                                                                 |
| `Duration` | a duration: a quantity with a duration unit, or such a string          |
| `Size`     | a byte size: a quantity with a size unit, or such a string             |
| `Quantity` | any quantity, or a string holding one ([4.9](#49-quantity-types))      |
| `Date`     | a string in the Date grammar                                           |
| `Time`     | a string in the Time grammar                                           |
| `DateTime` | a string in the DateTime grammar                                       |
| `IPv4`     | a string in the IPv4 grammar                                           |
| `IPv6`     | a string in the IPv6 grammar                                           |
| `CIDR`     | a string in the CIDR grammar                                           |
| `SemVer`   | a string in the SemVer grammar                                         |

The grammars of the typed kinds are in [section 2.7](#27-grammars-of-typed-kinds). Each typed kind also accepts a value already of that kind, as delivered by another format. Builtin type names cannot be redeclared (`DRL0016`).

#### 4.10.2 The prelude

Every schema can use these quantity types without declaring them. A schema's own declaration of the same name takes precedence.

| Type        | Units and factors                                  |
|-------------|----------------------------------------------------|
| `Percent`   | `%`: 0.01, so `25%` is one quarter; no bare number |
| `K8sCpu`    | `""`: 1 (cores), `m`: 0.001                        |
| `K8sMemory` | `""`: 1 (bytes); `k M G T P`: powers of 1000;      |
|             | `Ki Mi Gi Ti Pi`: powers of 1024                   |

### 4.11 Environment variables

A schema can claim environment variables for fields. A checking tool may read the claimed variables as a layer of the configuration; without such a request the environment is never read. How variables become values is up to the tool that reads them.

- `@env("NAME")` after a field's type claims the variable `NAME`; its value lands at that field's path. `@env` is the only field annotation: any other name in that position is `DRL0023`.
- `env_prefix "P_"` in a record claims, for each field of that record whose type is not a record, the variable named by the prefix and the field name in upper case with `-` written as `_`. So `ib-disable` under `env_prefix "NCCL_"` claims `NCCL_IB_DISABLE`. A field's own `@env` takes precedence. A record has at most one `env_prefix` (`DRL0002`). A variable under a claimed prefix that no field claims is an error of the environment translation.
- Claims follow nested records, through type names, optionals, and refinements, but not lists, maps, or unions, whose paths depend on the data. A prefix applies to the fields of its own record only, not to nested records.
- Variables are strings. Against `Int` and `Bool` they get extra readings ([section 6.4](#64-guided-readings)).

```text
server {
  port: Port @env("SERVICE_PORT") = 8080
}

database {
  env_prefix "SERVICE_DB_"
  host: String                 # claims SERVICE_DB_HOST
  port: Port = 5432            # claims SERVICE_DB_PORT
}
```

`env_prefix` is a keyword only when a string follows it, so `env_prefix: Int` declares a field.

### 4.12 Reserved words

These words have a meaning in some positions of a schema. Outside those positions they are ordinary identifiers.

| Word               | Meaning, and where                                        |
|--------------------|-----------------------------------------------------------|
| `type`             | starts a type declaration at the top level, when a name   |
|                    | follows                                                   |
| `import`           | starts an import at the top level, when a string follows  |
| `def`              | starts a definition at the top level, when an identifier  |
|                    | follows                                                   |
| `version`          | declares the version at the top level, when a string      |
|                    | follows                                                   |
| `enum`             | starts an enum type, at any type position                 |
| `units`            | follows `Quantity` to start a units list                  |
| `env_prefix`       | starts a prefix claim, when a string follows              |
| `env`              | the field annotation `@env(...)` after a field's type     |
| `where`            | starts a predicate after a type or default                |
| `it`               | the constrained value in predicates                       |
| `parent`, `root`   | start references in predicates; `root.` starts a          |
|                    | reference hole, and neither may start a hole name         |
| `len`, `present`   | functions, when `(` follows, in predicates                |
| `sum`, `min`       | functions, when `(` follows, in predicates                |
| `max`              | a function, when `(` follows, in predicates               |
| `all`, `any`       | quantifiers, when `(` follows, in predicates              |
| `count`            | a quantifier, when `(` follows, in predicates             |
| `in`               | separates a quantifier's name from its items              |

`true`, `false`, and `null` are keywords everywhere ([section 1.5](#15-identifiers-and-keywords)); a field with one of these names must be quoted. A field named `it`, `parent`, or `root` can be declared, but a predicate cannot name it bare; a path such as `root.it` reaches it.

### 4.13 Schema validation

A schema is validated once, before any configuration is checked. A schema with a validation error checks no configuration.

| Code      | Problem                                                                |
|-----------|------------------------------------------------------------------------|
| `DRL2101` | a type name that is not builtin, declared, or in the prelude           |
| `DRL2102` | a type that reaches itself without a list, map, or record in between   |
| `DRL2103` | a field predicate names a sibling that does not exist, or a refinement |
|           | names anything but `it`                                                |
| `DRL2105` | an imported schema with a field, record block, rest, or `env_prefix`   |
| `DRL2106` | a type or definition name declared by two linked files                 |
| `DRL2107` | imports that lead back to a file on the way to them                    |
| `DRL2108` | a `=~` pattern that is not a string literal regular expression         |
| `DRL2109` | a map key type that is not a string type                               |
| `DRL2110` | a field default that does not fit the field's type                     |
| `DRL2111` | a hyphenated name in a predicate that also reads as a subtraction      |
|           | (warning)                                                              |
| `DRL2112` | a definition reading what only a call site has, or a parameter's path  |
|           | into an argument that has none                                         |
| `DRL2113` | definitions that use themselves, directly or through others            |

A field predicate's bare names are checked against the record's fields; in a record with a rest clause any name is accepted. References through `parent` and `root` are checked against the data when the predicate runs.

## 5. Predicates

A predicate is the expression after `where`. This chapter defines its grammar and how it is evaluated. Where predicates appear, and when they run, is in [section 4.4.4](#444-field-predicates) and [section 6.9](#69-predicates).

### 5.1 Kinds of predicate

| Kind            | Written after                           | May read      |
|-----------------|-----------------------------------------|---------------|
| field predicate | a field: `port: Int where it > 0`       | `it`, fields  |
| type refinement | a declaration: `type P = Int where ...` | `it`          |

A refinement that names anything but `it` is `DRL2103` ([section 4.8.7](#487-refinements)).

### 5.2 Grammar

```text
expr     ::= or ("==>" expr)?
or       ::= and ("||" and)*
and      ::= cmp ("&&" cmp)*
cmp      ::= sum (cmp_op sum)* | sum "=~" sum
cmp_op   ::= "<" | "<=" | ">" | ">=" | "==" | "!="
sum      ::= product (("+" | "-") product)*
product  ::= unary (("*" | "/" | "%") unary)*
unary    ::= ("-" | "!") unary | atom
atom     ::= literal | ("it" | ref) every? | call | quantified | "(" expr ")"
literal  ::= number | quantity | string | raw_string | "true" | "false" | "null"
ref      ::= ("root" "." | ("parent" ".")*) ident ("." (ident | string))*
every    ::= "[" "*" "]" ("[" "*" "]" | "." (ident | string))*
call     ::= function "(" expr ")" | ident "(" (expr ("," expr)*)? ")"
function ::= "len" | "present" | "sum" | "min" | "max"
quantified ::= ("all" | "any" | "count") "(" ident "in" expr ":" expr ")"
```

- A predicate continues on the next line wherever it cannot end: inside parentheses, after a line ending in a binary operator, and before a line starting with one other than `-` and `+`, which may start a value. Elsewhere a newline ends it ([section 3.1.1](#311-line-breaks)).

  ```text
  routes: [Route] where all(r in it:
    r.timeout <= 30s && r.retries < 5)
  port: Int where 1 <= it
    && it <= 65535
  ```
- A name that is neither one of these functions nor a definition ([section 4.3.2](#432-definitions)) is `DRL0019`. A builtin function called with other than one argument, or a definition with other than one argument per parameter, is `DRL0020`.
- The name a quantifier binds may not be `it`, `parent`, or `root` (`DRL0013`).
- Holes and templates are not predicate literals (`DRL0013`). There are no list or object literals.
- `it` takes no path: `it.port` is `DRL0013`. Name the field instead: in `x: { port: Int } where x.port > 0`, the sibling `x` is the constrained value. `it` and a reference may be followed by `[*]` ([section 5.4.5](#545-every-item)).
- A bare identifier is a reference, never a string. `mode == "fast"` compares with a string; `mode == fast` compares with the field `fast`.
- A quoted string in the first position is a string literal, not a reference. Later segments of a reference may be quoted: `root.server."max-port"`.

### 5.3 Precedence

From lowest to highest:

| Level | Operators                   | Associativity                                    |
|-------|-----------------------------|--------------------------------------------------|
| 1     | `==>`                       | right: `a ==> b ==> c` is                        |
|       |                             | `a ==> (b ==> c)`                                |
| 2     | `\|\|`                      | left                                             |
| 3     | `&&`                        | left                                             |
| 4     | `<` `<=` `>` `>=` `==` `!=` | chained (section 5.3.1)                          |
|       | `=~`                        | none: `a =~ b =~ c` is `DRL0013`                 |
| 5     | `+` `-`                     | left                                             |
| 6     | `*` `/` `%`                 | left                                             |
| 7     | unary `-` and `!`           | prefix                                           |

So `a + b * c < d && !e ==> f || g` is `(((a + (b * c)) < d) && (!e)) ==> (f || g)`. `!` binds tightly, as in C and Rust: write `!(a == b)`, or `a != b`. The words `and`, `or`, `not`, and `matches` are ordinary names.

Binary `-` and `+` need a space before a digit: `it -1` is `it` followed by the literal `-1`, which is `DRL0013` ([section 1.9](#19-operators)).

A `-` inside a name is part of it, as in kebab-case keys: `max-min` is the field `max-min`, not `max - min`. When every part of such a name also names a field, the schema is warned (`DRL2111`) if the hyphenated field exists, and the error for a missing field suggests the subtraction otherwise.

#### 5.3.1 Chained comparisons

A chain of comparisons means each adjacent pair, joined by `&&`. `1 <= it <= 65535` means `1 <= it && it <= 65535`, and `a < b <= c` means `a < b && b <= c`. Any mix of comparison operators may chain.

### 5.4 References

#### 5.4.1 `it`

`it` is the value being constrained: the field's value in a field predicate, or the checked value in a refinement. In a field predicate on an optional field that is missing, `it` is missing ([section 5.9](#59-missing-values)).

#### 5.4.2 Names

A bare name `n` in a field predicate is the sibling field `n`: the member `n` of the record holding the constrained field. Inside a quantifier's body, the quantifier's own name is its item instead ([section 5.5.1](#551-quantifiers)). Further segments read into the value: `limits.rps` is the member `rps` of the sibling `limits`.

A bare name that is not a field of the record is `DRL2103`, unless the record has a rest clause.

The bare name `inf` is infinity, and `-inf` its negation, as in `where it <= inf`. A field named `inf` is reached by a path, such as `root.inf`.

#### 5.4.3 `parent`

`parent.n` is the member `n` of the object that encloses the record holding the constrained field. Each further `parent.` steps up one more object. Steps skip list indexes, so for a record inside a list, `parent` reaches the object holding the list. A record inside a map needs one step for the map and one for the object holding it.

```text
parallelism {
  pipeline: Int where parent.model.num_layers % it == 0
}

routes: {[String]: { port: Int where it < parent.parent.max_port }}
max_port: Int

xs: [{ v: Int where it < parent.limit }]
limit: Int
```

Stepping above the top of the configuration is `DRL2008`.

#### 5.4.4 `root`

`root.a.b` is the value at the absolute path `a.b` from the top of the configuration. A reference reads keys only; list items cannot be named.

#### 5.4.5 Every item

`[*]` after a reference or `it` stands for every item of the list there, or every value of the object or map there, and the segments after it read into each: `it[*].port` is the `port` of every item of `it`. A path may hold several `[*]`, and every value it reaches is gathered into one list, in document order: `root.spec.containers[*].ports[*]` is every port of every container.

- The result is a list, for `all`, `any`, `count`, `len`, `sum`, `min`, and `max`, or to compare for equality.
- An item without a segment's key adds nothing, so a container without `ports` is skipped.
- `[*]` on a value that is neither a list nor an object, or on a missing value, adds nothing. On a value not known yet, the whole result waits for it.

```text
routes: [Route] where all(t in it[*].timeout: t <= 30s)
spec: Spec where count(p in root.spec.containers[*].ports[*]: p.port == 80) <= 1
```

### 5.5 Functions

| Function     | Argument                       | Result                            |
|--------------|--------------------------------|-----------------------------------|
| `len(x)`     | a list, an object, or a string | the number of items, members, or  |
|              |                                | Unicode scalar values; missing or |
|              |                                | unknown stays so                  |
| `present(x)` | any                            | `true` unless `x` is missing      |
| `sum(x)`     | a list of numbers, durations,  | their total; `0` for no items     |
|              | or sizes                       |                                   |
| `min(x)`     | the same                       | the least item; missing for none  |
| `max(x)`     | the same                       | the greatest item; missing for    |
|              |                                | none                              |

Definitions are called the same way ([section 4.3.2](#432-definitions)).

`len` of any other kind is `DRL2008`. `present` is `true` for an unbound hole, since it has a value once bound. `sum`, `min`, and `max` treat a missing list as one with no items; items of different groups ([section 5.6](#56-comparison)), or of a kind other than those listed, are `DRL2008`. An item not known yet makes the result unknown.

```text
methods: [Method] where len(it) >= 1
cert: String? where tls ==> present(it)
shares: [Int] where sum(it) == 100
```

#### 5.5.1 Quantifiers

`all(x in xs: body)`, `any(x in xs: body)`, and `count(x in xs: body)` evaluate `body` with the name `x` standing for each item of the list `xs`, or each value of the object `xs`, in order.

| Form    | Result                                                                  |
|---------|-------------------------------------------------------------------------|
| `all`   | `true` when `body` holds for every item, `true` for no items            |
| `any`   | `true` when `body` holds for some item, `false` for no items            |
| `count` | how many items `body` holds for                                         |

```text
ports: [Port] where all(p in it: p >= 1024)
routes: {[String]: Route} where any(r in it: r.handler == "health")
replicas: [Replica] where count(r in it: r.primary) == 1
```

- `x` names the item like a field: `r.handler` reads into it. Inside `body`, `x` shadows a field of the same name. Outside `body` it names nothing (`DRL2103`).
- A missing `xs` has no items. An `xs` that is not a list or an object is `DRL2008`.
- `all` stops at the first item for which `body` is false and `any` at the first for which it holds, as `and` and `or` do ([section 5.10](#510-three-valued-logic)): an item not known yet does not matter once one item decides. Otherwise an unknown item makes the result unknown.

### 5.6 Comparison

Operands are grouped by what they compare as:

| Operand   | Values                                                      |
|-----------|-------------------------------------------------------------|
| number    | Int, Decimal, Infinity, and quantity-type values (by        |
|           | base-unit value)                                            |
| duration  | Duration values, by nanoseconds                             |
| size      | Size values, by bytes                                       |
| string    | String values                                               |
| boolean   | `true`, `false`                                             |
| date      | Date values, in calendar order                              |
| time      | Time values, by value: `12:00:00.5` is `12:00:00.500`       |
| datetime  | DateTime values: as instants when both have an offset, as   |
|           | wall-clock times when neither has one                       |
| version   | SemVer values, by precedence, which ignores build metadata  |
| unordered | IPv4, IPv6, CIDR, `null`, lists, objects, annotated values  |

- Numbers, durations, sizes, strings, dates, times, datetimes, and versions support all six comparisons, each within its own group. Numbers compare exactly by value, so `1 == 1.0` and `1.5 == 1.50` hold; `-inf` is less than every other number and `inf` greater, and each equals itself. Strings compare by Unicode scalar values, in order.
- Booleans and unordered values support only `==` and `!=`, within the same group. Lists and objects are equal when they hold the same data in the same order, wherever each was written.
- A string literal compares with a date, time, datetime, version, or address as a value of that kind: `it >= "2026-01-01"` on a Date reads the literal as a date. A literal the kind's grammar does not read is `DRL2008`.
- A datetime with an offset and one without do not compare, even for equality: `==` is `false` and the orderings are `DRL2008`.
- `==` and `!=` with `null` apply to every value: `x == null` holds only when `x` is `null`, so `port == null` is `false` for a number. Ordering with `null` is `DRL2008`.
- Any other pair, such as a number with a string or a duration with a number, is `DRL2008`.

```text
timeout: Duration where it > 0s            # duration with duration
mode: String where it != "legacy"          # string with string
x: Int where it == "1"                     # DRL2008: number with string
release: Date where it >= "2026-01-01"     # a date with a date literal
version: SemVer where "1.2.0" <= it < "2.0.0"
```

#### 5.6.1 Pattern matching

`text =~ pattern` holds when the regular expression `pattern` is found somewhere in the string `text`. It is not anchored, as in JSON Schema's `pattern`: write `^` and `$` to match the whole string.

```text
tag: String where it =~ r"^v\d+(\.\d+)*$"     # v1, v1.2, v1.2.3
host: String where it =~ "internal"          # anywhere in the text
```

- The pattern is a string literal; a raw string keeps backslashes as written. Its syntax is that of the Rust `regex` crate: Perl-like classes and repetition, without backreferences or look-around, so a match takes time linear in the text.
- A pattern that is not a string literal, or that is not a regular expression, is `DRL2108`, found when the schema is validated.
- A missing `text` matches nothing. A `text` that is not a string is `DRL2008`.

### 5.7 Arithmetic

All arithmetic is exact.

| Operation     | Operands                  | Result                              |
|---------------|---------------------------|-------------------------------------|
| `+`, `-`, `*` | numbers                   | the exact number                    |
| `/`           | integers                  | the quotient, truncated toward zero |
| `%`           | integers                  | the remainder, with the sign of the |
|               |                           | left operand                        |
| `+`, `-`      | two durations, two sizes  | a duration, a size                  |
| `*`           | duration or size, integer | a duration or a size                |
| unary `-`     | number, duration, size    | the negation                        |

An integer here is a value that came from an Int, or a sum, difference, or product of such values; `2.0` is not one. Every other combination is `DRL2008`, as are division by zero and a sum whose operands differ so much in scale that the exact result would need more than 10000 digits.

`+`, `-`, `*`, and unary `-` also take infinities, with the usual signs: `inf + 1 == inf` and `-2 * inf == -inf`. A result with no defined value, such as `inf - inf` or `0 * inf`, is `DRL2008`, as are `/` and `%` with an infinity.

```text
num_heads: Int where hidden_size % it == 0
world_size: Int where it == tensor * pipeline * data
x: Int where -7 / 2 == -3 && -7 % 2 == -1        # holds
x: Decimal where it / 2 == 1                     # DRL2008: `/` needs integers
```

### 5.8 Quantity literals

A quantity literal in a predicate, such as `0s` or `64Gi`, takes its meaning from the operand it is combined with:

1. With a duration, it is read as a duration; a unit that is not a duration unit is `DRL2008`.
2. With a size, it is read as a size, likewise.
3. With a number, and when the constrained value's type is a quantity type, it is read with that type's units; a unit the type does not list is `DRL2008`.
4. Otherwise the default units apply ([section 2.5](#25-quantities)).

```text
timeout: Duration where it > 0s               # 0s is a duration
memory: K8sMemory where it <= 64Gi            # 64Gi read with K8sMemory units
cpu: K8sCpu where it < 1                      # 500m < 1 holds
limit: K8sMemory where it >= request          # both compared in bytes
```

The units of the constrained value's type are used even when the literal is compared with another field.

### 5.9 Missing values

An optional field that is missing, or a reference to a location that does not exist, is a missing value.

| Use                    | Result                      |
|------------------------|-----------------------------|
| `<`, `<=`, `>`, `>=`   | `false`                     |
| `==`, `!=`             | missing equals only missing |
| arithmetic, `-`, `len` | missing                     |
| as a condition         | `false`                     |
| `present(x)`           | `false`                     |

So a constraint on an optional field is false when the field is missing unless the predicate guards it:

```text
x: Int? where it > 0                          # DRL2001 when x is missing
x: Int? where present(it) ==> it > 0          # holds when x is missing
```

Because a missing value as a condition is `false`, `not (it > 0)` holds when `it` is missing.

### 5.10 Three-valued logic

A value that is not known yet is unknown: a value that is still a hole or a template. Each unknown records the holes it waits for.

- A comparison or arithmetic with an unknown operand is unknown, waiting for the union of what both operands wait for.
- `!` of unknown is unknown.
- `&&`, `||`, and `==>` decide when one side does:

| `a`     | `b`     | `a && b`  | `a \|\| b` | `a ==> b` |
|---------|---------|-----------|----------|-----------|
| false   | unknown | false     | unknown  | true      |
| true    | unknown | unknown   | true     | unknown   |
| unknown | false   | false     | unknown  | unknown   |
| unknown | true    | unknown   | true     | true      |
| unknown | unknown | unknown   | unknown  | unknown   |

A predicate whose result is unknown becomes a residual contract instead of a failure ([section 6.11](#611-residual-contracts)).

```text
gpus: Int = ${GPUS}
world_size: Int where it == tensor * 2 && it <= gpus     # deferred until GPUS is bound
```

### 5.11 Evaluation order and errors

Operands are evaluated left to right. `&&`, `||`, and `==>` evaluate their right side only when the left side does not decide the result, so `x == 0 || 10 / x > 1` never divides by zero.

The result of a predicate must be a boolean, missing, or unknown. Any other result, as in `x: Int where it`, is `DRL2008`. Every evaluation error is `DRL2008`, reported at the predicate.

## 6. Checking

Checking decides whether a configuration conforms to a schema and gives its values their meaning. This chapter defines the steps of a check, the readings of values, and the diagnostics a check reports.

### 6.1 Conformance

A check takes a configuration value, a validated schema ([section 4.13](#413-schema-validation)), and optional bindings: named values supplied from outside the configuration. It returns:

1. every diagnostic it found;
2. the residual contracts: constraints it could not decide yet ([section 6.11](#611-residual-contracts));
3. how many `where` clauses held;
4. the checked configuration, when no diagnostic is an error.

The configuration is checked against the schema's top-level record, or against a type expression the check is given for the whole document, such as `[User]` or `{[String]: User}`. That type is written as in a schema, may be refined with `where`, and names the schema's types; it is validated with the schema, so an unknown name in it is `DRL2101`. It replaces the top-level record entirely, so the record's fields, `@env` claims, and `env_prefix` do not apply. The reference implementation takes it as `--type`.

A configuration conforms to a schema when the check reports no error. Deferring a constraint is never an error, so a configuration with unbound holes may conform; its residual contracts say what remains to be proved.

The configuration may come from one Darl document or from several sources layered into one value. How sources are layered, and how other formats become values, is outside this specification.

### 6.2 Elaboration order

A check runs these steps in order:

1. **Insert defaults.** For every field that has a default and whose key is missing, the default is inserted, as the lowest layer. Defaults are inserted inside nested records, list items, map values, and inserted defaults. Inside a union, the defaults are those of the first alternative the value fits.
2. **Bind holes.** External holes take their values from the bindings, then reference holes take the values at their paths in the tree with defaults ([section 6.8](#68-hole-binding)).
3. **Check types.** The value and the schema are walked together. Strings and quantities are read as the types ask ([section 6.4](#64-guided-readings)); unknown keys, missing fields, and mistyped values are reported; type refinements are evaluated as their types are checked.
4. **Evaluate field predicates.** Every field `where` clause is evaluated against the finished tree ([section 6.9](#69-predicates)).

Because defaults are inserted before holes are bound, a reference hole can name a defaulted value. Because field predicates run last, a predicate can read any field, whatever the order of fields in the schema.

### 6.3 Elaborated values

Checking builds a new tree; the configuration is not changed.

- A value read as a typed kind, such as the string `"10.0.0.1"` read as an IPv4 address, becomes a value of that kind. It records that it was elaborated and keeps where it was written, so a diagnostic can say that a string in the source was read as an address.
- A value of a quantity type keeps its written form, such as `500m`, along with its exact base-unit value.
- An inserted default records that it came from the schema, so a diagnostic about it points at the schema.
- A value that fails its type stays in the tree as written.

### 6.4 Guided readings

A guided reading is a type-directed coercion: the type the schema expects decides how a value is read, so the string `"10.0.0.1"` becomes an address where the schema asks for `IPv4` and stays a string elsewhere. Without an expected type, nothing is coerced.

When the schema asks for a type, these value kinds are accepted. Any other kind is a type error.

| Type                     | Accepted values                                          |
|--------------------------|----------------------------------------------------------|
| `Any`                    | any value                                                |
| `Bool`                   | a boolean                                                |
| `Int`                    | an integer; never a decimal such as `1.0` or a string    |
| `Decimal`                | a decimal or an integer, both exact                      |
| `Inf`                    | the symbol `inf` or `-inf`; never the string `"inf"`     |
| `@Name T`                | a value annotated `@Name` whose value is a `T`           |
| `String`                 | a string; numbers are never turned into strings          |
| `Ident`                  | a string with identifier shape                           |
| `Null`                   | `null`                                                   |
| `Duration`, `Size`       | a value of the kind; a quantity with one of its units; a |
|                          | string holding such a quantity                           |
| `Date`, `Time`,          | a value of the kind; a string in the kind's grammar      |
| `DateTime`, `IPv4`,      |                                                          |
| `IPv6`, `CIDR`, `SemVer` |                                                          |
| `Quantity`               | a quantity; a string holding one                         |
| quantity type            | a number, a quantity, or a string holding either         |
| enum                     | a string equal to one of its members                     |
| `[T]`                    | a list whose items are `T`                               |
| `{[K]: V}`               | an object with keys of type `K` and values of type `V`   |
| record                   | an object matching the record, as in section 6.5         |

- A number where a `Duration` or `Size` is expected is `DRL2009`, because `30` could mean seconds or milliseconds; write `30s` or `"30s"`.
- A quantity whose unit does not fit the type is `DRL2002`: `500m` is not a `Size`.
- A string the type's grammar does not read is `DRL2007`.
- Values from environment variables are always strings, so against `Int` they also accept a decimal integer string, and against `Bool` the strings `true`, `false`, `1`, and `0`. Values from files never get these readings.

```text
host: IPv4                 # host = "10.0.0.1" is read as an address
timeout: Duration          # timeout = 30s and timeout = "30s" are both 30 seconds
timeout: Duration          # timeout = 30 is DRL2009
day: Date                  # day = "2026-02-30" is DRL2007
```

### 6.5 Closed records

A value checked against a record must be an object (`DRL2002` otherwise).

- Each key the record lists is checked against its field's type.
- A key the record does not list is checked against the rest type when the record has a rest clause, and is `DRL2004` otherwise. The diagnostic names the closest listed key when one is near.
- A listed field whose key is missing takes its default when it has one, is allowed when its type is optional, and is `DRL2003` otherwise.

```text
timeot = 5                 # DRL2004: unknown key; did you mean `timeout`?
                           # and DRL2003 for the missing `timeout`
```

### 6.6 Optional, missing, and null

Missing and null are different: a key that is not there is missing; a key whose value is `null` is present.

| Field type     | Key may be missing | Value may be null |
|----------------|--------------------|-------------------|
| `T`            | no                 | no                |
| `T?`           | yes                | no                |
| `T \| Null`    | no                 | yes               |
| `(T \| Null)?` | yes                | yes               |
| `T = v`        | yes, `v` is used   | no                |

```text
x: Int?                    # x: null is DRL2002: expected Int, found null
```

In predicates, `present(x)` tells a missing optional field from a present one ([section 5.9](#59-missing-values)).

### 6.7 Values supplied when checking

A value supplied when checking, rather than by the configuration, is a field whose value is a hole ([section 6.8](#68-hole-binding)). A schema gives such a field a hole as its default, so a configuration need not mention it; a configuration may also write the hole itself, as `gpus = ${GPUS}`. The reference implementation takes bindings as `--bind NAME=VALUE`, or from a file with `--bind-file FILE`.

```text
# Supplied by the deployment, with `--bind REPLICAS_MAX=8`.
replicas_max: Int = ${REPLICAS_MAX} where it >= 1
replicas: Int where 1 <= it <= replicas_max
```

- Once its hole is bound, the field is checked like any other.
- While its hole is unbound, the field is unknown: predicates that read it may be deferred ([section 5.10](#510-three-valued-logic)).
- When a field holds a single hole and its `where` clause reads only `it`, the clause is part of the hole's type: a solver or contract reasoning about another constraint that reads the hole assumes it. A clause never assumes itself. Above, with `replicas = 3` and no bindings, a solver finds that `replicas` fails when `REPLICAS_MAX = 1`, and that the clause of `replicas_max` fails when `REPLICAS_MAX = 0`.
- A binding whose name is not the first segment of a `${NAME}` hole in the configuration or in a schema default is `DRL5002`.

### 6.8 Hole binding

#### 6.8.1 External holes

`${NAME}` takes the value bound to `NAME`. A dotted name such as `db.host` reads into nested objects of the bindings: the member `host` of the binding `db`. When several layers of bindings are given, the first layer that binds a name wins. A hole whose name has no binding stays a hole.

#### 6.8.2 Reference holes

`${root.path}` takes the value at `path`, an absolute path in the configuration after external holes are bound and defaults inserted. The value is taken as written, before it is checked; it is then checked against the type at the hole's position, so one value may be read differently in two places.

- A path that names no location is `DRL5003`.
- References that lead back to themselves are `DRL5004`, reported once per cycle with every location in it.
- A reference to a value that is itself an unbound hole stays that hole.

#### 6.8.3 Templates

Each hole in a template is bound as above. A hole bound to a scalar is replaced by the scalar's canonical text; a hole bound to a list, an object, or `null` is `DRL5005`. A template whose holes are all bound becomes a String. A template with unbound holes stays a template.

```text
server {
  port = 8080
  url = "https://${PUBLIC_HOST}:${root.server.port}"
}
```

With `PUBLIC_HOST` bound to `"example.com"`, `url` is the string `"https://example.com:8080"`.

#### 6.8.4 Unbound holes

A hole or template that is still unbound when the type pass reaches it passes, and its type becomes a residual contract with the condition that its value must have that type. Every predicate that reads it is unknown.

### 6.9 Predicates

- A type refinement is evaluated when its type is checked, after the base type accepts the value. If it is false the value fails its type (`DRL2001`), and inside a union the alternative does not fit.
- A field predicate is evaluated after the type pass, with `it` bound to the field's value, or missing when the field is missing.
- A field predicate is not evaluated when its field, or any value it reads, failed its type or is a missing required field. Such a predicate records nothing, because its result would mean nothing; the type error is already reported.
- A predicate that holds is counted as proved. One that is false is `DRL2001`, with a note for each value it read. One that cannot be evaluated is `DRL2008`. One that is unknown becomes a residual contract.

```text
error[DRL2001 constraint-violated]: `workers`: constraint violated
   = note: `workers` is 4
   = note: `gpus` is 2
```

### 6.10 Unions

A value checked against `A | B | C` is checked against each alternative in order. The first alternative the value fits is used, with its readings and defaults; later alternatives are not tried. An alternative fits when it reports no error, so an alternative whose only problem is a deferred constraint fits. A value that fits none is `DRL2006`, with a note giving the first reason each alternative rejected it.

```text
host: IPv4 | String        # "10.0.0.1" is read as IPv4; "db.internal" as String
x: Int | Bool              # x = "s" is DRL2006
```

Order matters: in `String | IPv4`, every string fits `String` first and is never read as an address.

### 6.11 Residual contracts

A residual contract is a constraint the check could not decide because it reads holes that have no value yet. Each contract is also reported as `DRL5001`, with severity info. A later check with more bindings, or a loader at startup, can decide it.

A contract holds:

| Part      | Contents                                                                 |
|-----------|--------------------------------------------------------------------------|
| path      | the constrained location, such as `world_size`                           |
| condition | a `where` clause, as schema text, or a type a hole's value must have     |
| needs     | the holes it waits for, sorted, as written without `${}`, such as `PORT` |
|           | or `root.server.port`                                                    |
| values    | every known value the condition reads, by the name it uses, `it` first   |
|           | when the constrained value is known                                      |

```text
gpus: Int = ${GPUS}
tensor: Int
world_size: Int where it == tensor * 2 && it <= gpus
port: Int
```

With `tensor = 4`, `world_size = 8`, `port = ${PORT}`, and no bindings, the check passes and defers three contracts. Written as JSON, as a checking tool may write them:

```json
[
  { "path": "port", "condition": { "type": "Int" }, "needs": ["PORT"], "values": {} },
  { "path": "gpus", "condition": { "type": "Int" }, "needs": ["GPUS"], "values": {} },
  {
    "path": "world_size",
    "condition": { "where": "it == tensor * 2 && it <= gpus" },
    "needs": ["GPUS"],
    "values": { "it": 8, "tensor": 4 }
  }
]
```

A checking tool may also write a `where` clause's residual: the condition with every known value written in, reading only literals and one variable per hole it waits for. Each variable has a name, `v1`, `v2`, in the order the condition first reads them; the hole; the kind of value it holds; and the constraints its declared types add, written over the variable. A residual is closed, so it can be decided without the configuration or the schema. For `world_size` above, `it == tensor * 2` is known to hold, so the residual is `8 <= v1`, where `v1` is `GPUS`, an `Int`. A residual reads `present(x)` of a variable as true, since a bound hole has a value, and a tool writes none for a condition that reads an unbound hole through `max`, `min`, `sum`, a quantifier, `[*]`, or a template.

A reference hole that leads to an unbound external hole waits for the external name: `url = "http://${HOST}:${root.port}"` with `port = ${PORT}` needs `HOST` and `PORT`.

### 6.12 Diagnostic codes

#### 6.12.1 Ranges

Every diagnostic has a code `DRL` followed by four digits, and a short name, such as `unknown-key` for `DRL2004`; [Diagnostic codes](../crates/darl/docs/codes.md) has a section for each. From version 1.0, a code and its name keep their meaning and are never reused. Before 1.0, any version of this specification may renumber or retire codes, as it may change anything else ([section 7.2](#72-version-names)).

| Range     | Area                                                            |
|-----------|-----------------------------------------------------------------|
| `DRL00nn` | Darl syntax, in data and schema files                           |
| `DRL1fnn` | reading other formats; `f` is the format, `nn` the rule;        |
|           | defined by the tools that read them                             |
| `DRL20nn` | configuration errors found by checking                          |
| `DRL21nn` | schema errors found by validation                               |
| `DRL30nn` | warnings any configuration may get, with or without a schema    |
| `DRL40nn` | resource limits                                                 |
| `DRL50nn` | holes and residual contracts                                    |
| `DRL60nn` | comparing two versions of a schema                              |
| `DRL7nnn` | a host program's types cannot take a value the schema accepted; |
|           | defined by each library binding, such as `darl::serde`     |

All codes are errors except `DRL5001`, which is info, and `DRL0028`, `DRL2111`, and the `DRL30nn` codes, which are warnings. Only errors make a configuration fail to conform.

#### 6.12.2 Syntax

| Code      | Meaning                                                                 |
|-----------|-------------------------------------------------------------------------|
| `DRL0001` | a block inside an inline object                                         |
| `DRL0002` | a duplicate key, label, declaration, unit, rest clause, or `env_prefix` |
| `DRL0003` | `#:schema` without a path                                               |
| `DRL0004` | a hole in a key or dotted path                                          |
| `DRL0005` | an invalid escape sequence                                              |
| `DRL0006` | an invalid hole, neither `${NAME}` nor `${root.path}`                   |
| `DRL0007` | a literal word that is not a number or quantity; quote text             |
| `DRL0008` | `#:schema` after the first item                                         |
| `DRL0009` | a multi-line string line indented less than its closing `"""`           |
| `DRL0010` | text after an opening `"""` on the same line                            |
| `DRL0011` | a number whose exponent is out of range                                 |
| `DRL0012` | an unexpected character; unquoted text must be an identifier or literal |
| `DRL0013` | a token that does not fit the grammar at its position                   |
| `DRL0014` | a hole without `}` on the same line                                     |
| `DRL0015` | an unterminated string                                                  |
| `DRL0016` | a builtin type redeclared                                               |
| `DRL0017` | an optional field with a default                                        |
| `DRL0018` | a `type` or `def` declaration below the top level                       |
| `DRL0019` | an unknown function or definition in a predicate                        |
| `DRL0020` | a function or definition called with the wrong number of arguments      |
| `DRL0021` | an invalid unit in `Quantity units`                                     |
| `DRL0022` | a unit factor that is not a positive number                             |
| `DRL0023` | an annotation other than `@env`                                         |
| `DRL0024` | a default from which no type can be inferred                            |
| `DRL0025` | a `#:darl` version that is not `major.minor`                            |
| `DRL0026` | a `#:darl` version the tool does not read                               |
| `DRL0027` | a `#:darl` directive after `#:schema` or an item                        |
| `DRL0028` | an unknown `#:name` directive before the first item (warning)           |
| `DRL0029` | a typed entry inside a list                                             |
| `DRL0030` | a typed entry inside a typed entry's value                              |
| `DRL0031` | a schema `version` that is not a SemVer version                         |

#### 6.12.3 Checking and schema validation

| Code      | Meaning                                                                 |
|-----------|-------------------------------------------------------------------------|
| `DRL2001` | a `where` clause is false                                               |
| `DRL2002` | a value of a kind its type does not allow                               |
| `DRL2003` | a required field is missing and has no default                          |
| `DRL2004` | a key the record does not list                                          |
| `DRL2005` | a string that is not one of an enum's members                           |
| `DRL2006` | a value that fits none of a union's alternatives                        |
| `DRL2007` | a string that the expected type's grammar does not read                 |
| `DRL2008` | a `where` clause that cannot be evaluated, such as one dividing by zero |
| `DRL2009` | a plain number where a duration or size is expected                     |
| `DRL2101` | a type name the schema does not declare                                 |
| `DRL2102` | types that refer to each other without a value in between               |
| `DRL2103` | a `where` clause naming a field that does not exist, or a refinement    |
|           | naming anything but `it`                                                |
| `DRL2105` | an imported schema with a field, record block, rest, or `env_prefix`    |
| `DRL2106` | a type or definition name declared by two linked files                  |
| `DRL2107` | imports that lead back to a file on the way to them                     |
| `DRL2108` | a `=~` pattern that is not a string literal regular expression          |
| `DRL2109` | a map key type that is not a string type                                |
| `DRL2110` | a field default that does not fit the field's type                      |
| `DRL2111` | a hyphenated name in a predicate that also reads as a subtraction       |
| `DRL2112` | a definition reading what only a call site has, or a parameter's path   |
|           | into an argument that has none                                          |
| `DRL2113` | definitions that use themselves, directly or through others             |

#### 6.12.4 Limits and holes

| Code      | Meaning                                                               |
|-----------|-----------------------------------------------------------------------|
| `DRL4001` | input nested deeper than the nesting limit                            |
| `DRL4002` | a number with more digits than the digit limit                        |
| `DRL4003` | YAML aliases that expand to more nodes than the alias expansion limit |
| `DRL5001` | a constraint or type deferred until a hole is bound (info)            |
| `DRL5002` | a binding that no hole reads                                          |
| `DRL5003` | a `${root.path}` hole naming a location that does not exist           |
| `DRL5004` | `${root.path}` holes that lead back to themselves                     |
| `DRL5005` | a hole inside a string bound to a list, an object, or `null`          |
| `DRL6001` | a configuration the old schema accepts and the new one rejects        |
| `DRL6002` | a change not proven to keep every old configuration valid             |

#### 6.12.5 Configuration warnings

A checking tool reads every configuration file for mistakes no schema is needed to see, and reports each as a warning. A caller may leave out any of these codes.

| Code      | Meaning                                                                |
|-----------|------------------------------------------------------------------------|
| `DRL3001` | a YAML scalar, such as `no` or `0755`, that YAML 1.1 readers read as a |
|           | boolean or a number, though this reading keeps it a string             |
| `DRL3002` | a JSON or YAML integer beyond 2^53, which readers holding numbers as   |
|           | doubles change, or a Darl or KDL integer beyond 64 bits                |
| `DRL3003` | a secret as plain text: a string under a key whose last word is        |
|           | `password`, `passwd`, `secret`, `token`, or `credentials`, or `key`    |
|           | after `access`, `api`, `encryption`, `private`, `secret`, or `signing` |
| `DRL3004` | a layer that replaces a value with one of another kind, such as a      |
|           | string over a number; `null`, holes, and templates replace anything    |
| `DRL3005` | a layer that sets the value a lower layer already has                  |
| `DRL3006` | a decimal no double holds, with more digits than a double keeps or     |
|           | beyond its range, which readers holding numbers as doubles change      |

### 6.13 A document's own types

A data file's `type` declarations and typed entries ([section 3.9](#39-types-in-a-document)) form its inline schema:

- The inline schema's declarations are the file's `type` declarations.
- Each typed entry is a field at its path, with the entry's type and `where` clause and no default.
- Every record on the way to a typed entry is open, as is the top, so entries written without a type are not checked by it.

A check applies the inline schema like any schema. When the file also has a schema, from `#:schema` or given to the checking tool, both apply, and the configuration conforms only when it conforms to each. A diagnostic that both schemas report, such as one about a hole, is reported once. A file with an inline schema can be checked without any other schema.

```text
port: Port = 80800          # DRL2001: Port allows 1 to 65535
```

## 7. Versioning

This chapter says how versions of this specification are named and what a version may change.

### 7.1 This version

This document is version 0.1.0 of the Darl language specification, a draft. It describes the language as the reference implementation accepts it today.

### 7.2 Version names

A version is named `major.minor.patch`, three non-negative integers joined by `.`, such as `0.1.0` or `1.2.2`, as TOML and YAML name theirs.

- A patch version, such as `1.2.3` after `1.2.2`, changes only the text of this specification: corrections and clarifications. It never changes which files are valid or what they mean, so tools and files do not tell patch versions apart.
- A minor version, such as `1.3` after `1.2`, may only add to the language: new forms that were errors before, new diagnostic codes, and new readings of values that were errors before. A file that is valid under one minor version is valid under every later minor version of the same major version and means the same thing.
- A new builtin type name enters only as a prelude type, which a schema's own `type` declaration of that name shadows, so no schema that declares the name becomes invalid. A new reserved word is contextual and means something only where it was an error before, as `import` does only before a string.
- The value keywords are `true`, `false`, and `null`, fixed for a major version: every other bare word in a value position is a symbol, so a minor version adds no bare value literal, which would change what an existing symbol means.
- A major version may change the meaning of valid files or make them invalid.
- While the major version is `0`, the language is a draft and any minor version may change it. Version 0.1 changed it: a value follows `=`, where 0.0 wrote it after `:`.

### 7.3 The `#:darl` header

A file may name the version it was written for in a `#:darl` header, its first directive ([section 1.4](#14-directives)). The header names the major and minor version only, as YAML's `%YAML 1.2` directive does, since a patch version never changes what a file means: a file written for version 0.1.0 starts with `#:darl 0.1`.

```text
#:darl 0.1
#:schema ./server.schema.darl

name = "api-gateway"
```

- A tool reads a file whose version has the tool's major version and a minor version no newer than the tool's. A newer minor or major version is `DRL0026`, naming the file's version and the ones the tool reads, since the file may use forms the tool would misread. While the major version is `0`, a tool reads only the minor versions since the last one that changed the language, so a reference implementation of 0.1 rejects `#:darl 0.0` as `DRL0026` too.
- A file without the header is read as the newest version the tool supports. Since minor versions only add, a file written for an older minor version means the same.
- Tools that write Darl, such as a converter or a formatter, write the header with the version they implement, so new files record it.

### 7.4 Schema versions

The version of the language is separate from the version of a particular schema. A schema declares its own with `version "1.2.0"` at its top level ([section 4.3.5](#435-schema-versions)): a SemVer version, as a string.

#### 7.4.1 Compatibility

A new schema is compatible with an old one when it accepts every configuration the old one accepts. A comparison of two schemas reports each change that may break this:

- **Breaking** (`DRL6001`): there is a configuration the old schema accepts and the new one rejects. The report shows one, and the tool has checked it against both schemas.
- **Not proven** (`DRL6002`): the comparison cannot show that every old configuration still passes, and found no configuration that fails.

Changes that keep every old configuration valid: adding an optional field or one with a default, adding an enum member, opening a record with a rest clause, widening a type (`Int` to `Decimal`, an enum of identifiers to `Ident`, anything to `Any`, a type to a union holding it), and widening a `where` range. `Ident` to `String` is breaking, since `String` rejects the symbols `Ident` accepts. A `where` clause compares by its range when it only compares `it` with literals joined by `&&`, such as `1 <= it <= 65535`; an unchanged clause always holds, and any other change is not proven.

A breaking or unproven change is allowed when the version shows it, as SemVer and Cargo read versions: the major version goes up, or, before 1.0, the minor version does. Without a `version` in both schemas, no such change is allowed.

## Appendix: Design notes

Each item records a choice a reader might expect to go the other way, and names the chapter that states it.

1. **Predicate functions.** `sum`, `min`, `max`, `all`, `any`, and `count`, and the `=~` operator, are part of the language ([sections 5.5 and 5.6.1](#55-functions)). A pattern is a string literal rather than `/re/`, since `/` is division.
2. **Symbolic checking.** The language checks ground values and defers what waits for a binding ([Checking](#6-checking)). Deciding deferred constraints for every binding, with a solver, is a tool's job; the reference tool writes them as SMT-LIB 2 for any solver.
3. **Map key types.** A key type must be a string type (`DRL2109`, [section 4.8.3](#483-maps)).
4. **Reference cycles in predicates.** Allowed: each predicate reads the checked configuration, never another predicate's result, so a cycle between predicates has no effect.
5. **Canonical path quoting.** A path segment is quoted when it is not an identifier, or when it is `true`, `false`, or `null`, which read as keywords bare.
6. **Number grammar.** A leading `+` and `_` between digits are part of the grammar ([Lexical structure](#1-lexical-structure)).
7. **Comparing typed kinds.** Dates, times, datetimes, and versions order, and a string literal compares with a typed value as its kind ([section 5.6](#56-comparison)). Addresses and CIDR blocks compare only for equality.
8. **Comparing with `null`.** `==` and `!=` with `null` apply to every value ([section 5.6](#56-comparison)).
9. **Siblings with non-identifier names.** A quoted first segment in a predicate is a string literal, so a sibling such as `"max port"` is reached by its whole path from `root`: `root.limits."max port"`.
10. **Where `?` makes a key optional.** Only a `?` on the field's whole written type: `x: Int | String?` and a field typed by `type O = Int?` are required. A key's optionality is visible where the field is written.
11. **Enum and unit lists.** Separators are required and duplicates are rejected, as in every other list ([sections 4.8.5 and 4.9](#485-enums)).
12. **Checking defaults.** A default is checked against its field's type when the schema is validated (`DRL2110`, [section 4.4.3](#443-defaults)).
13. **Type agreement of external holes.** Not checked separately: a bound value is checked at every position the hole is written, so every use's type must accept it.
14. **Grammars of typed kinds.** The grammars in [Values](#2-values) are the language's own. DateTime and Time are narrower than RFC 3339 (`T` and `Z` upper case, no space for `T`, no leap seconds), and IPv6 is wider than RFC 5952: it accepts every text form, such as uncompressed or upper-case addresses, and prints the canonical one.
15. **Byte order mark.** Skipped at the start of a source ([Lexical structure](#1-lexical-structure)).
16. **Decimal quantity amounts.** Rejected (`DRL0007`): `1.5s` is written `1500ms`, so every quantity is an exact count of its unit.
17. **Decimal scale.** The written digits are kept, so `1.50` prints as written, and predicates compare by value, so `1.50 == 1.5` holds.
18. **Minor versions.** A minor version adds builtin type names only as prelude types, which a schema's own declaration of the same name shadows, and reserved words only where they were errors before ([section 7.2](#72-version-names)).
19. **Infinity.** Infinity is the symbol `inf`, read as infinity only where a schema names `Inf`, as a symbol means a member only where a schema names its enum ([section 2.3.4](#234-infinity)). So syntax reserves no word for it, `Int` and `Decimal` stay finite, and the quoted `"inf"` is always a string. There is no NaN, which no comparison could describe.
20. **Annotations.** A value's annotation, such as `@Ref "MyBucket"`, is for the program reading the configuration, so Darl keeps and checks it but gives it no meaning ([section 2.10](#210-annotations)). It is a kind of its own rather than an object key, so it never collides with data, and `@` is the sign of an annotation everywhere in Darl, as `@env` is for fields.
21. **Definitions.** `def` names a reusable expression, and a call means its body with the arguments put in place of the parameters, so definitions add no meaning a predicate could not already state ([section 4.3.2](#432-definitions)). The keyword is a noun, as `type` is. Parameters take no types, since every argument is a value the predicate already checks, and recursion is forbidden, so checking still ends and constraints stay expressible for a solver.
22. **No parameters.** A value supplied when checking is a field whose value is a hole ([section 6.7](#67-values-supplied-when-checking)), so one mechanism, holes, covers it; predicates read one namespace, the fields; and besides `version` and `import`, `type` and `def` are the only top-level declarations.
23. **References in holes.** A reference hole is written `${root.path}`, with the same `root.` that starts an absolute reference in predicates ([section 5.4](#54-references)), so one spelling names a location everywhere, and `@` is left to annotations. Because a hole name cannot start with `root` or `parent`, references relative to the hole, such as `${parent.port}`, can arrive later as a form that is an error today.
24. **`=` for values, `:` for types.** Each sign has one meaning in every file: `:` starts a type and `=` starts a value, so a data entry `port = 8080`, a schema field `port: Int = 8080`, and a typed entry in a data file share one form, and no lookahead tells a typed entry from a plain one ([sections 3.2 and 3.9](#32-entries)). Unit factors are values, so `Quantity units { m = 0.001 }` uses `=` too, while map types `{[String]: Int}` keep `:` because both sides are types.

; Darl highlights. No two patterns capture the same node, so editors
; that let the first pattern win and those that let the last agree.

(comment) @comment

(directive_name) @keyword.directive
(directive_value) @string.special.path

; Strings and holes

(escape_sequence) @string.escape

(hole
  "${" @punctuation.special
  "}" @punctuation.special)
(hole_name) @variable

[
  (string)
  (raw_string)
  (multiline_string)
] @string

; Literals

[
  (number)
  (quantity)
] @number

(boolean) @boolean
(null) @constant.builtin
(symbol) @constant.builtin

; Keys

(entry key: (key_path [(identifier) (string) (raw_string)] @property))
(block key: (key_path [(identifier) (string) (raw_string)] @property))

; Declarations

(type_name) @type
(def_declaration name: (identifier) @function)
(parameters (identifier) @variable.parameter)
(enum_type (identifier) @constant)
(units (identifier) @constant)

; Annotations

(annotation "@" @attribute)
(env_annotation "@" @attribute)
(annotation_name) @attribute

; Calls

((call function: (identifier) @function.builtin)
  (#any-of? @function.builtin "len" "present" "sum" "min" "max" "all" "any" "count"))
((call function: (identifier) @function.call)
  (#not-any-of? @function.call "len" "present" "sum" "min" "max" "all" "any" "count"))

; Names: builtin types, other capitalized names as types, and the names
; predicates start from.

((reference . (identifier) @type.builtin)
  (#any-of? @type.builtin
    "Any" "Bool" "Int" "Decimal" "Inf" "String" "Ident" "Null" "Duration" "Size"
    "Quantity" "Date" "Time" "DateTime" "IPv4" "IPv6" "CIDR" "SemVer"))
(quantity_type (identifier) @type.builtin)

((reference . (identifier) @variable.builtin)
  (#any-of? @variable.builtin "it" "parent" "root"))

((reference . (identifier) @constant.builtin)
  (#eq? @constant.builtin "inf"))

((reference . (identifier) @type)
  (#match? @type "^[A-Z]")
  (#not-any-of? @type
    "Any" "Bool" "Int" "Decimal" "Inf" "String" "Ident" "Null" "Duration" "Size"
    "Quantity" "Date" "Time" "DateTime" "IPv4" "IPv6" "CIDR" "SemVer"))

; Keywords and operators

[
  "def"
  "enum"
  "env_prefix"
  "import"
  "type"
  "units"
  "version"
  "where"
] @keyword

"in" @keyword.operator

[
  "==>"
  "||"
  "&&"
  "=="
  "!="
  "=~"
  "<"
  "<="
  ">"
  ">="
  "+"
  "-"
  "*"
  "/"
  "%"
  "!"
  "|"
  "?"
  "="
  "..."
] @operator

[
  "{"
  "}"
  "["
  "]"
  "("
  ")"
] @punctuation.bracket

[
  ":"
  ","
  "."
] @punctuation.delimiter

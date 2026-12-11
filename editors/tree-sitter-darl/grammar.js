/**
 * Tree-sitter grammar for Darl: data files and schemas, one grammar for
 * both, since they share their tokens and a schema's items are a data
 * file's items with types. Newlines are treated as whitespace and
 * separators are optional, so the tree is for highlighting and editor
 * structure; `darl check-config` and `darl check-schema` are the checks.
 *
 * The grammar follows docs/spec.md: section 1 for tokens, section 3 for
 * documents, section 4.2 for schemas, and section 5.2 for predicates.
 */

/// <reference types="tree-sitter-cli/dsl" />
// @ts-check

const PREC = {
  implies: 1,
  or: 2,
  and: 3,
  compare: 4,
  sum: 5,
  product: 6,
  unary: 7,
  union: 8,
  postfix: 9,
  annotation: 10,
  call: 11,
};

const RESERVED_WORDS = ['def', 'enum', 'env_prefix', 'import', 'type', 'units', 'version', 'where'];
const COMPARE_OPERATORS = ['<', '<=', '>', '>=', '==', '!=', '=~'];
const SUM_OPERATORS = ['+', '-'];
const PRODUCT_OPERATORS = ['*', '/', '%'];

/** `rule` repeated, each optionally followed by a comma. */
function commaOptional(rule) {
  return repeat(seq(rule, optional(',')));
}

module.exports = grammar({
  name: 'darl',

  extras: $ => [/\s/, $.comment],

  word: $ => $.identifier,

  rules: {
    source_file: $ => seq(
      repeat($.directive),
      repeat(seq($._item, optional(','))),
      optional($._root_value),
    ),

    // A document that is one value: one that cannot start an item.
    _root_value: $ => choice(
      $.list,
      $.object,
      $.number,
      $.quantity,
      $.hole,
      $.boolean,
      $.null,
    ),

    // ------------------------------------------------------------------
    // Lexical structure (spec section 1)
    // ------------------------------------------------------------------

    comment: _ => token(seq('#', /[^\n]*/)),

    directive: $ => seq(
      field('name', alias(token(prec(2, choice('#:darl', '#:schema'))), $.directive_name)),
      field('value', alias(token.immediate(/[ \t][^\n]*/), $.directive_value)),
    ),

    identifier: _ => /[A-Za-z_][A-Za-z0-9_-]*/,

    string: $ => seq(
      '"',
      repeat(choice($.string_content, $.escape_sequence, $.hole)),
      token.immediate('"'),
    ),

    // Above a comment, so `#` in a string starts none; a `$` not starting
    // a hole is text, and is its own token so `${` still starts a hole.
    string_content: _ => choice(
      token.immediate(prec(1, /([^"\\$\n]|\$[^{"\\\n])+/)),
      token.immediate('$'),
    ),

    escape_sequence: _ => token.immediate(seq(
      '\\',
      choice(/[ntr"\\$]/, /u\{[0-9A-Fa-f]{1,6}\}/),
    )),

    // `r"..."` and `r#"..."#`, which ends at the first `"#`. More `#`s
    // need an external scanner, which this grammar does without.
    raw_string: _ => token(choice(
      seq('r"', /[^"\n]*/, '"'),
      seq('r#"', /([^"\n]|"+[^"#\n])*"*/, '"#'),
    )),

    multiline_string: _ => token(seq('"""', /[ \t]*\n/, repeat(/[^\n]*\n/), /[ \t]*"""/)),

    hole: $ => seq('${', field('name', $.hole_name), '}'),

    hole_name: _ => token.immediate(/[ \t]*[A-Za-z_][^}\n]*/),

    // A literal word: a number, or a quantity when a unit follows.
    number: _ => token(seq(
      optional(/[+-]/),
      /\d[\d_]*/,
      optional(seq('.', /\d[\d_]*/)),
      optional(seq(/[eE]/, optional(/[+-]/), /\d+/)),
    )),

    quantity: _ => token(seq(/\d+/, choice(/[A-Za-z]+/, '%'))),

    boolean: _ => choice('true', 'false'),

    null: _ => 'null',

    // ------------------------------------------------------------------
    // Items (spec sections 3.1 and 4.2)
    // ------------------------------------------------------------------

    _item: $ => choice(
      $.entry,
      $.block,
      $.type_declaration,
      $.def_declaration,
      $.import,
      $.version,
      $.env_prefix,
      $.rest,
    ),

    // Reserved words are identifiers outside their positions (spec
    // section 4.12), so each may be a key.
    _key: $ => choice(
      $.identifier,
      alias(choice(...RESERVED_WORDS), $.identifier),
      $.string,
      $.raw_string,
    ),

    key_path: $ => seq($._key, repeat(seq('.', $._key))),

    // `key = value`, a field `key: Type @env("X") = value where expr`, or
    // a typed entry `key: Type = value`: `:` starts a type, `=` a value.
    // A `where` after a value always starts its clause, so `where` is a
    // key only at the start of a document or after a block or comma.
    entry: $ => prec.right(seq(
      field('key', $.key_path),
      choice(
        seq(
          ':',
          field('type', $._expression),
          optional($.env_annotation),
          optional(seq('=', field('value', $._expression))),
        ),
        seq('=', field('value', $._expression)),
      ),
      optional($.where_clause),
    )),

    block: $ => seq(
      field('key', $.key_path),
      optional('?'),
      field('body', $.object),
    ),

    type_declaration: $ => prec.right(seq(
      'type',
      field('name', alias($.identifier, $.type_name)),
      '=',
      field('type', $._expression),
      optional($.where_clause),
    )),

    def_declaration: $ => seq(
      'def',
      field('name', $.identifier),
      field('parameters', $.parameters),
      '=',
      field('body', $._expression),
    ),

    parameters: $ => seq('(', optional(seq($.identifier, repeat(seq(',', $.identifier)))), ')'),

    import: $ => seq('import', field('path', $.string)),

    version: $ => seq('version', field('version', $.string)),

    env_prefix: $ => seq('env_prefix', field('prefix', $.string)),

    rest: $ => seq('...', optional(seq(':', field('type', $._expression)))),

    env_annotation: $ => seq('@', alias('env', $.annotation_name), '(', $.string, ')'),

    where_clause: $ => seq('where', field('predicate', $._expression)),

    // ------------------------------------------------------------------
    // Values, types, and predicates (spec sections 3, 4.8, and 5.2)
    // ------------------------------------------------------------------

    _expression: $ => choice(
      $._primary,
      $.annotated,
      $.optional_type,
      $.union_type,
      $.binary_expression,
      $.unary_expression,
    ),

    _primary: $ => choice(
      $.number,
      $.quantity,
      $.string,
      $.raw_string,
      $.multiline_string,
      $.hole,
      $.boolean,
      $.null,
      $.symbol,
      $.reference,
      $.call,
      $.every,
      $.list,
      $.object,
      $.map_type,
      $.enum_type,
      $.quantity_type,
      $.parenthesized,
    ),

    // `-inf`: a symbol a schema may read as negative infinity.
    symbol: _ => token(seq('-', /[A-Za-z_][A-Za-z0-9_-]*/)),

    // `name`, `parent.port`, `root.server.host`: a symbol in data, a type
    // name in a type, a reference in a predicate.
    reference: $ => prec.left(seq(
      $.identifier,
      repeat(seq('.', choice($.identifier, $.string))),
    )),

    call: $ => prec(PREC.call, seq(
      field('function', $.identifier),
      field('arguments', $.arguments),
    )),

    arguments: $ => seq(
      '(',
      optional(seq(
        $._expression,
        repeat(seq(choice(',', ':', 'in'), $._expression)),
      )),
      ')',
    ),

    // `it[*]`, `root.spec.containers[*].ports[*]`: every item of a list.
    every: $ => prec.left(PREC.postfix, seq(
      $._expression,
      '[', '*', ']',
      repeat(choice(
        seq('[', '*', ']'),
        seq('.', choice($.identifier, $.string)),
      )),
    )),

    list: $ => seq('[', commaOptional($._expression), ']'),

    object: $ => seq('{', repeat(seq($._item, optional(','))), '}'),

    map_type: $ => seq('{', '[', field('key', $._expression), ']', ':', field('value', $._expression), '}'),

    enum_type: $ => seq('enum', '{', commaOptional(choice($.identifier, $.string)), '}'),

    quantity_type: $ => prec.right(seq(
      alias('Quantity', $.identifier),
      optional(seq('units', $.units)),
    )),

    units: $ => seq('{', commaOptional(seq(choice($.identifier, $.string), '=', $.number)), '}'),

    parenthesized: $ => seq('(', $._expression, ')'),

    annotated: $ => prec.right(PREC.annotation, seq(
      $.annotation,
      $._expression,
    )),

    annotation: $ => seq('@', field('name', alias(token.immediate(/[A-Za-z_][A-Za-z0-9_-]*/), $.annotation_name))),

    optional_type: $ => prec(PREC.postfix, seq($._expression, token.immediate('?'))),

    union_type: $ => prec.left(PREC.union, seq($._expression, '|', $._expression)),

    unary_expression: $ => prec(PREC.unary, seq(choice('-', '!'), $._expression)),

    binary_expression: $ => choice(
      prec.right(PREC.implies, seq($._expression, '==>', $._expression)),
      prec.left(PREC.or, seq($._expression, '||', $._expression)),
      prec.left(PREC.and, seq($._expression, '&&', $._expression)),
      ...COMPARE_OPERATORS.map(operator =>
        prec.left(PREC.compare, seq($._expression, operator, $._expression))),
      ...SUM_OPERATORS.map(operator =>
        prec.left(PREC.sum, seq($._expression, operator, $._expression))),
      ...PRODUCT_OPERATORS.map(operator =>
        prec.left(PREC.product, seq($._expression, operator, $._expression))),
    ),
  },
});

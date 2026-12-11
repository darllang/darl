// The TextMate grammar, run by the engine VS Code uses: each line of a
// sample is tokenized, and chosen tokens must carry the expected scope.

"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const oniguruma = require("vscode-oniguruma");
const textmate = require("vscode-textmate");

const GRAMMAR_PATH = path.join(__dirname, "..", "syntaxes", "darl.tmLanguage.json");
const WASM_PATH = require.resolve("vscode-oniguruma/release/onig.wasm");
const SCOPE = "source.darl";

/** The grammar, loaded once into a registry backed by Oniguruma. */
async function loadGrammar() {
  const wasm = fs.readFileSync(WASM_PATH).buffer;
  await oniguruma.loadWASM(wasm);
  const registry = new textmate.Registry({
    onigLib: Promise.resolve({
      createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
      createOnigString: (text) => new oniguruma.OnigString(text),
    }),
    loadGrammar: async (scope) =>
      scope === SCOPE
        ? textmate.parseRawGrammar(fs.readFileSync(GRAMMAR_PATH, "utf8"), GRAMMAR_PATH)
        : null,
  });
  return registry.loadGrammar(SCOPE);
}

/** Each token of `text` as `{ text, scope }`, its innermost scope. */
function tokenize(grammar, text) {
  let state = textmate.INITIAL;
  const tokens = [];
  for (const line of text.split("\n")) {
    const result = grammar.tokenizeLine(line, state);
    for (const token of result.tokens) {
      tokens.push({
        text: line.slice(token.startIndex, token.endIndex),
        scope: token.scopes[token.scopes.length - 1],
      });
    }
    state = result.ruleStack;
  }
  return tokens;
}

/** The scope of the first token whose text is `text`. */
function scopeOf(tokens, text) {
  const token = tokens.find((candidate) => candidate.text === text);
  assert.ok(token, `no token ${JSON.stringify(text)}`);
  return token.scope;
}

test("a schema's declarations, keys, types, and predicates", async () => {
  const grammar = await loadGrammar();
  const tokens = tokenize(
    grammar,
    [
      "type Port = Int where 1 <= it <= 65535",
      "server {",
      '  port: Port @env("PORT") = 8080',
      "  timeout: Duration where it >= 5s",
      "  url: String where len(it) > 0",
      "}",
    ].join("\n"),
  );
  assert.equal(scopeOf(tokens, "type"), "keyword.other.type.darl");
  assert.equal(scopeOf(tokens, "Port"), "entity.name.type.darl");
  assert.equal(scopeOf(tokens, "Int"), "support.type.builtin.darl");
  assert.equal(scopeOf(tokens, "where"), "keyword.other.darl");
  assert.equal(scopeOf(tokens, "it"), "variable.language.darl");
  assert.equal(scopeOf(tokens, "<="), "keyword.operator.darl");
  assert.equal(scopeOf(tokens, "server"), "variable.other.property.darl");
  assert.equal(scopeOf(tokens, "@env"), "storage.type.annotation.darl");
  assert.equal(scopeOf(tokens, "5s"), "constant.numeric.quantity.darl");
  assert.equal(scopeOf(tokens, "len"), "support.function.darl");
});

test("a data file's directive, strings, holes, and literals", async () => {
  const grammar = await loadGrammar();
  const tokens = tokenize(
    grammar,
    [
      "#:schema ./app.schema.darl",
      "# a comment",
      'host = "db-${ENV}\\n"   # trailing',
      "floor = -inf",
      'pattern = r"^\\d+$"',
      'version = "1.4.0"',
      '"quoted key" = true',
      "script = \"\"\"",
      "  echo ${PORT}",
      "  \"\"\"",
      "after = 1_000",
    ].join("\n"),
  );
  assert.equal(scopeOf(tokens, "#:schema"), "keyword.control.directive.darl");
  assert.equal(scopeOf(tokens, " ./app.schema.darl"), "string.unquoted.path.darl");
  assert.equal(scopeOf(tokens, "# a comment"), "comment.line.number-sign.darl");
  assert.equal(scopeOf(tokens, "db-"), "string.quoted.double.darl");
  assert.equal(scopeOf(tokens, "ENV"), "variable.other.hole.darl");
  assert.equal(scopeOf(tokens, "\\n"), "constant.character.escape.darl");
  assert.equal(scopeOf(tokens, "# trailing"), "comment.line.number-sign.darl");
  assert.equal(scopeOf(tokens, "-inf"), "constant.language.infinity.darl");
  assert.equal(scopeOf(tokens, "^\\d+$"), "string.quoted.raw.darl", "no escapes in raw strings");
  assert.equal(scopeOf(tokens, "version"), "variable.other.property.darl", "a reserved word as a key");
  assert.equal(scopeOf(tokens, '"quoted key"'), "variable.other.property.darl");
  assert.equal(scopeOf(tokens, "PORT"), "variable.other.hole.darl", "holes in multi-line strings");
  assert.equal(scopeOf(tokens, "after"), "variable.other.property.darl", "the multi-line string ended");
  assert.equal(scopeOf(tokens, "1_000"), "constant.numeric.darl");
});

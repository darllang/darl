# tree-sitter-darl

A [tree-sitter](https://tree-sitter.github.io) grammar for Darl data files and schemas, with highlight queries, for editors that read tree-sitter grammars, such as Neovim, Helix, and Zed. The [project README](../../README.md) describes the language, and [`docs/spec.md`](../../docs/spec.md) is the grammar this one follows.

One grammar reads both data files and schemas: they share their tokens, and a schema's items are a data file's items with types. Newlines count as whitespace and separators are optional, so the tree serves highlighting and editor structure while `darl check-config` and `darl check-schema` stay the checks. Raw strings with more than one `#`, such as `r##"..."##`, need an external scanner, which this grammar does without; `r"..."` and `r#"..."#` are read.

## Highlights

`queries/highlights.scm` uses the common capture names: `@property` for keys, `@type` and `@type.builtin` for types, `@keyword` for `type`, `where`, `enum`, and the other reserved words, `@variable.builtin` for `it`, `parent`, and `root`, `@function.builtin` for `len` and the other predicate functions, `@attribute` for annotations, and `@string`, `@number`, and `@comment`. No two patterns capture the same node, so editors that let the first pattern win and those that let the last agree.

## Development

The generated parser in `src/` is committed, so editors build it without the tree-sitter CLI. After changing `grammar.js`, regenerate it and run the tests:

```sh
npm install
npx tree-sitter generate
npx tree-sitter test      # test/corpus trees and test/highlight captures
```

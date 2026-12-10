# Roadmap

Planned work. Each language feature here is a new form that is an error today, so it can arrive in a minor version without changing what existing files mean ([Versioning](docs/spec.md#7-versioning)).

## Language

Words a user defines should look and work like the ones the language provides.

- [x] **Definitions.** `def even(n) = n % 2 == 0` names a reusable constraint; a call stands for its body, with no recursion, so checking stays decidable.
- [ ] **Type parameters.** Write a pattern such as `NonEmpty<T>` or `Pair<T>` once and reuse it at any element type.
- [ ] **User-defined typed strings.** Declare a type read from strings with its own grammar, ordering, and canonical form, as the builtin `IPv4`, `SemVer`, and `Date` are. Today the closest form is `String where it =~ "..."`, which checks the text but gives no ordering or canonical form.
- [ ] **Shared schema libraries.** Import schemas by package name and version rather than by path.

## Tooling

- [x] Move schema inference and the compatibility check out of the checker, into the `darl` command.
- [x] Residual constraints: a deferred `where` clause is recorded with every known value written in and each unbound hole as a typed variable, written in `--contracts` JSON; the SMT encoder reads only the residual.
- [x] `--prover <command>`: decide residuals with an external program over a JSON-lines protocol, and `check-compat --undecided` writes undecided refinement changes as residuals.
- [x] Decide deferred constraints without a solver where ranges suffice, and leave solving to provers behind `--prover`: the versioned prover protocol in `darl::protocol` and the SMT-LIB encoding stay here, and solver sessions moved out of this repository, into `darl-knight`.
- [x] Every-item paths in predicates, such as `root.spec.containers[*].ports[*]`, so checks over any configuration can be written as Darl rules rather than in Rust.
- [x] Traversal traits, `MapValue` for value trees and `VisitType` for schema types, replacing the recursion passes wrote for themselves.
- [x] `VisitExpr` for predicate expressions, used by the validator, definition expansion, and the predicate checker. The evaluator and the printer still match on every expression, since each computes a result rather than visiting.
- [x] Short names beside diagnostic codes, such as `DRL2004 unknown-key`, and a page per code: [crates/darl/docs/codes.md](crates/darl/docs/codes.md), printed by `darl explain`.
- [x] SARIF output for CI code scanning: `--format sarif`.
- [x] `darl export` to TOML and YAML, not only JSON.
- [x] Extend the rounding lint: `DRL3002` warns about Darl and KDL integers beyond 64 bits as well as JSON and YAML ones beyond 2^53, and `DRL3006` about decimals no double holds.
- [x] Edits as path operations (set, remove, push) that keep the comments and layout of the file they change: `darl::syntax::edit`.
- [x] `darl json-schema`: a schema as JSON Schema 2020-12, for editors and validators that read JSON Schema.
- [x] `darl lsp`: a language server with diagnostics, hover, completion, go to definition, quick fixes, and formatting, reading open schemas from the editor.
- [x] Editor packages: a tree-sitter grammar and a VS Code extension.
- [ ] Prebuilt `darl` binaries for each release, so editors and CI need no Rust toolchain.

## Project

- [ ] A public process for proposing changes to the language.

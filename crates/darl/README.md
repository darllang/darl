# The darl command

The `darl` command checks, formats, and converts configurations against Darl schemas; the [project README](../../README.md) shows how to use it.

It loads configurations from files of any format: it picks each file's reader by its extension, and layers files, environment variables, and assignments into one configuration. Its environment variable rules are specified in [`docs/env.md`](docs/env.md). A Rust program loads files the same way through the library's `load` module, with `cargo add darl --no-default-features --features load`.

## Layering

A configuration is built from ordered layers, each translated on its own first.

1. Precedence, lowest first: schema defaults, files in the order given, environment variables, then values set on the command line.
2. Object meets object: merge key by key, recursively.
3. Any other pair: the higher layer replaces the lower one. Lists are replaced, never appended. `null` is a value, not a deletion.
4. Every replacement is recorded with both values and their sources, so a diagnostic can name the source that wrote a value and the one it overrode.

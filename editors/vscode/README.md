# Darl for VS Code

Highlighting for Darl files, and, through the `darl lsp` language server, checks as you type, hover, completion, and formatting for Darl files and the JSON, TOML, and YAML files a Darl schema checks. The [project README](https://github.com/darllang/darl#readme) describes the language.

## Setup

Install the `darl` command, which the extension runs as `darl lsp`:

```sh
cargo install darl
```

If `darl` is not on your `PATH`, set `darl.path` to the command.

## Features

- **Highlighting** of data files and schemas: keys, types, `where` clauses, strings with holes, quantities, and annotations.
- **Diagnostics** as you type, with each problem's code, such as `DRL2001`, and a quick fix for a misspelled key, type, or enum member.
- **Hover** on a key shows its field as the schema writes it, with its type, default, and `where` clause, and the types it names.
- **Completion** of the keys an object may have, of enum members and booleans after a key, and of type names in a schema.
- **Go to definition** from a key to its field in the schema, from a `#:schema` line to the schema, and from a type name to its declaration.
- **Formatting** of Darl files and schemas, as `darl fmt` lays them out.

## Settings

| Setting        | Default | Meaning                                              |
|----------------|---------|------------------------------------------------------|
| `darl.path`    | `darl`  | the command to run as `darl lsp`                     |
| `darl.schemas` | `{}`    | the schema for each pattern of JSON, TOML, and YAML  |

A Darl file names its schema with a `#:schema` line. Other files are checked only when `darl.schemas` assigns them a schema: each schema path, relative to the workspace folder, maps to one glob pattern or a list of them.

```json
{
  "darl.schemas": {
    "app.schema.darl": ["deploy/*.yaml", "app.json"]
  }
}
```

A schema open in the editor is read as you edit it, so the files it checks are rechecked before you save it.

## Development

```sh
npm install
npm test          # the TextMate grammar, run by the engine VS Code uses
npm run package   # darl-0.0.1.vsix, to install with "Install from VSIX"
```

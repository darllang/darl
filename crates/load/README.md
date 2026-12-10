# darl-load

Loads configurations and checks them against Darl schemas: the part of the `darl` command that reads files, so other tools can check as it does.

- Reads Darl, JSON, TOML, YAML, and KDL, from files or text, picking each file's reader by its extension.
- Layers several files, the environment variables a schema claims, and `PATH=VALUE` overrides into one configuration.
- Finds the schema from a `#:schema` line, a path, or text, and checks the configuration against it with every hole bound.

`evaluate` does a whole check from a `Request`, and `diagnostic_json` writes a diagnostic as JSON. The [Darl repository](https://github.com/darllang/darl) has the language specification.

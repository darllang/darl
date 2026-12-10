# darl for Python

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as dicts with defaults filled in. The checks run in the same Rust code as `darl check-config`, through a native module, so they report the same diagnostics.

```bash
pip install darl
```

## Usage

```python
import darl

config = darl.load("app.toml", schema="app.schema.darl")
config = darl.loads('{"port": 80}', format="json", schema_text=schema)

try:
    darl.load("app.toml")
except darl.DarlError as error:
    print(error)                   # every diagnostic, as darl prints them
    error.diagnostics[0]["code"]   # such as "DRL2001"
```

Warnings are issued as `darl.DarlWarning` through Python's `warnings` module.

A schema can be a path or text, `${NAME}` holes fill from bindings you pass, and every diagnostic carries its code, message, file, line, and column. See [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result) for every option.

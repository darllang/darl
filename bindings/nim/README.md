# darl for Nim

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as `JsonNode` values with defaults filled in. The package opens `libdarl` with `std/dynlib`, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
nimble install darl
```

Set `DARL_LIBRARY` to the path of `libdarl` if the system does not find it.

## Usage

```nim
import std/json
import darl

type Config = object
  port: int
  mode: string

try:
  let config = loadFile("app.toml", schema = "app.schema.darl").to(Config)
  echo config.port
except DarlError as error:
  echo error.diagnostics[0].code
```

`loadText` loads a configuration held as text, and the parameters `schemaText`, `bindings` (a JSON object), `env`, `templated` (the request's `template`), and `onWarning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

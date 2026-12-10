# darl for Julia

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as dictionaries with defaults filled in. The package calls `libdarl` through `ccall`, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```julia
using Pkg; Pkg.add(url = "https://github.com/darllang/darl", subdir = "bindings/julia")
```

Set `DARL_LIBRARY` to the path of `libdarl` if the system does not find it.

## Usage

```julia
using Darl

config = Darl.load_file("app.toml"; schema = "app.schema.darl")
try
    Darl.load_text("{\"port\": 80}"; format = "json", schema_text = schema, on_warning = warning -> @warn warning.message)
catch error
    error isa DarlError && println(first(error.diagnostics).code)
end
```

`DarlError.diagnostics` holds each diagnostic with its code, message, notes, and labels, each label with its file, line, and column. The options `schema_text`, `bindings`, `env`, `template`, and `on_warning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

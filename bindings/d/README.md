# darl for D

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as `std.json` values with defaults filled in. The package calls `libdarl` through `extern(C)`, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
dub add darl
```

Build with `libdarl` where the linker finds it, such as `LIBRARY_PATH=/path/to/lib`, and set `LD_LIBRARY_PATH` to that folder when running.

## Usage

```d
import darl;
import std.stdio : writeln;

Options options = {schema: "app.schema.darl"};
try
{
    auto config = loadFile("app.toml", options);
    writeln(config["port"].integer);
}
catch (DarlException refused)
{
    writeln(refused.diagnostics[0].code);
}
```

`loadText` loads a configuration held as text, `libraryVersion` gives the library's version, and the `Options` fields `schema`, `schemaText`, `schemaName`, `bindings`, `env`, `template_`, and `onWarning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

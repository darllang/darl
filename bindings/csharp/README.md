# darl for C# and .NET

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as JSON nodes or as your own types with defaults filled in. The package calls `libdarl` through P/Invoke, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
dotnet add package DarlLang
```

It targets .NET 8 or later. Set `DARL_LIBRARY` to the path of `libdarl` if the system does not find it.

## Usage

```csharp
using DarlLang;

record AppConfig(int Port, string Mode);

JsonNode config = Darl.LoadFile("app.toml", new DarlOptions { Schema = "app.schema.darl" });
AppConfig typed = Darl.LoadText<AppConfig>("""{"port": 80}""", "json", new DarlOptions { SchemaText = schema });

try
{
    Darl.LoadFile("app.toml");
}
catch (DarlException error)
{
    Console.WriteLine(error.Diagnostics[0].Code); // such as "DRL2001"
}
```

Types decode with System.Text.Json, matching keys to properties without regard to case. `DarlOptions` also takes `Bindings`, `Env`, `Template`, and `OnWarning`, which match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

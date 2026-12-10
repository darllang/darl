# darl for Lua

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as Lua tables with defaults filled in. The rock calls `libdarl` through a small C module, the same Rust code as `darl check-config`, so it reports the same diagnostics. It reads JSON with [dkjson](https://github.com/LuaDist/dkjson), which LuaRocks installs with it.

```bash
luarocks install darl DARL_INCDIR=/path/to/include DARL_LIBDIR=/path/to/lib
```

`DARL_INCDIR` holds `darl.h` and `DARL_LIBDIR` holds `libdarl`; LuaRocks finds both without them when they sit in the system's usual places. The rock works with Lua 5.1 to 5.4 and LuaJIT.

## Usage

```lua
local darl = require("darl")

local config, err = darl.load_file("app.toml", { schema = "app.schema.darl" })
if not config then
  print(err.message, err.diagnostics[1].code)
end
```

A refused configuration returns `nil` and an error table holding `message` and `diagnostics`. `darl.load_text` loads a configuration held as text, and the options `format`, `name`, `schema_text`, `schema_name`, `bindings`, `env`, `template`, and `on_warning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result). Use `darl.null` for a JSON `null` in bindings.

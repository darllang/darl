# darl for Ruby

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as hashes with defaults filled in. The gem calls `libdarl` through Fiddle, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
gem install darl
```

Set `DARL_LIBRARY` to the path of `libdarl` if the system does not find it.

## Usage

```ruby
require "darl"

config = Darl.load_file("app.toml", schema: "app.schema.darl")
Darl.load_text('{"port": 80}', format: "json", schema_text: schema) { |warning| warn warning["message"] }
```

`Darl::Error#diagnostics` holds each diagnostic as a hash.

A schema can be a path or text, `${NAME}` holes fill from bindings you pass, and every diagnostic carries its code, message, file, line, and column. See [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result) for every option.

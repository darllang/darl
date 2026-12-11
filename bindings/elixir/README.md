# darl for Elixir

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as maps with defaults filled in. The package calls the same Rust code as `darl check-config` through a Rustler NIF, so it reports the same diagnostics and needs no `libdarl`.

```elixir
def deps do
  [{:darl, "~> 0.1.0"}]
end
```

Building the NIF needs a Rust toolchain with `cargo` on the path. Elixir 1.18 and later decode JSON with the built-in `JSON` module; older versions pull in Jason.

## Usage

```elixir
case Darl.load_file("app.toml", schema: "app.schema.darl") do
  {:ok, config} -> config["port"]
  {:error, %Darl.Error{diagnostics: [first | _]}} -> IO.puts(first.code)
end

config = Darl.load_text!(~s({"port": 80}), format: "json", schema_text: schema)
```

`load_file!/2` and `load_text!/2` return the map or raise `Darl.Error`, whose `diagnostics` holds each diagnostic as a `Darl.Diagnostic` with its labels as `Darl.Label` structs. The options `:schema_text`, `:schema_name`, `:bindings`, `:env`, `:template`, and `:on_warning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

# darl for Go

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and decode them into Go values with defaults filled in. The package calls `libdarl` through cgo, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
go get github.com/darllang/darl/bindings/go
```

Build with `libdarl` where the linker finds it, such as `CGO_LDFLAGS="-L/path/to/lib"`.

## Usage

```go
var cfg struct {
	Port int    `json:"port"`
	Mode string `json:"mode"`
}
err := darl.LoadFile("app.toml", &cfg, darl.Schema("app.schema.darl"))
var refused *darl.Error
if errors.As(err, &refused) {
	fmt.Println(refused.Diagnostics[0].Code)
}
```

The configuration decodes into `cfg` as `encoding/json` would. `LoadText` loads a configuration held as text, and the options `SchemaText`, `Bindings`, `Env`, `Template`, and `Warnings` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

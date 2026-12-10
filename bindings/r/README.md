# darl for R

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as lists with defaults filled in. The package calls `libdarl` through a small C wrapper and `.Call`, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```r
remotes::install_github("darllang/darl", subdir = "bindings/r")
```

Install with `libdarl` where the linker finds it, such as `LIBRARY_PATH=/path/to/lib`, and where the loader finds it at run time, such as `LD_LIBRARY_PATH=/path/to/lib`.

## Usage

```r
library(darl)

config <- darl_load_file("app.toml", schema = "app.schema.darl")
tryCatch(
  darl_load_text('{"port": 80}', format = "json", schema_text = schema, on_warning = function(warning) message(warning$message)),
  darl_error = function(error) print(error$diagnostics[[1]]$code)
)
```

A refused configuration signals a condition of class `darl_error`, whose `diagnostics` holds each diagnostic as a list. The arguments `schema_text`, `bindings`, `env`, `template`, and `on_warning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

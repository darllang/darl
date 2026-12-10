# darl for Haskell

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as aeson values, or any `FromJSON` type, with defaults filled in. The package calls `libdarl` through the FFI, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
cabal install --lib darl
```

Build with `libdarl` where the linker finds it, such as `cabal build --extra-lib-dirs=/path/to/lib`, and set `LD_LIBRARY_PATH` to that folder when running.

## Usage

```haskell
import Darl

main :: IO ()
main = do
  result <- loadFile defaultOptions {schema = Just (SchemaPath "app.schema.darl")} "app.toml"
  case result of
    Right config -> print config
    Left refused -> mapM_ (print . diagnosticCode) (errorDiagnostics refused)
```

`loadText` loads a configuration held as text, `loadFileAs` and `loadTextAs` decode it with its `FromJSON` instance, and the `Options` fields `schema`, `bindings`, `env`, `template`, `textFormat`, `textName`, and `onWarning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

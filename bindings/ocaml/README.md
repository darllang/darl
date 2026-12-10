# darl for OCaml

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as `Yojson.Safe.t` with defaults filled in. The library calls `libdarl` through C stubs, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
opam install darl
```

Build with `libdarl` where the linker finds it, such as `LIBRARY_PATH=/path/to/lib`.

## Usage

```ocaml
let () =
  match Darl.load_file ~schema:"app.schema.darl" "app.toml" with
  | Ok config -> print_endline (Yojson.Safe.to_string config)
  | Error error ->
      prerr_endline error.message;
      List.iter
        (fun (diagnostic : Darl.diagnostic) -> prerr_endline diagnostic.code)
        error.diagnostics
```

`Darl.load_text ~format:"json" ~schema_text:schema text` loads a configuration held as text. To decode into your own type, derive it with `ppx_yojson_conv` and map the result: `Result.map config_of_yojson`.

Both functions also take `~bindings`, `~env`, `~template`, and `~on_warning`, which match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

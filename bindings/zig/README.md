# darl for Zig

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as a `std.json.Value` or a type of yours with defaults filled in. The package links `libdarl` and calls it directly, the same Rust code as `darl check-config`, so it reports the same diagnostics. It needs Zig 0.17.

```bash
zig fetch --save git+https://github.com/darllang/darl
```

Build with `libdarl` where the linker finds it, or pass `-Ddarl-lib-dir=/path/to/lib` to the dependency.

## Usage

```zig
const Config = struct { port: i64, mode: []const u8 };

var diagnostics: darl.Diagnostics = .init(gpa);
defer diagnostics.deinit();
const config = darl.loadFileAs(Config, gpa, "app.toml", .{
    .schema = "app.schema.darl",
    .diagnostics = &diagnostics,
}) catch |err| switch (err) {
    error.Refused => {
        std.debug.print("{s}\n", .{diagnostics.errors[0].code});
        return err;
    },
    else => return err,
};
defer config.deinit();
```

A refusal returns `error.Refused` and fills `diagnostics` with the message and every diagnostic; a load that succeeds fills it with the warnings. `loadFile` and `loadText` return a `std.json.Value`, `loadTextAs` reads text into a type, and the options `schema_text`, `schema_name`, `bindings`, `env`, and `template` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

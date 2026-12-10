# darl for Swift

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as dictionaries or as your own `Decodable` types with defaults filled in. The package calls `libdarl` directly from Swift, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```swift
.package(url: "https://github.com/darllang/darl", from: "0.0.1")
```

SwiftPM reads a package only from its repository's root, so the manifest is `Package.swift` at the top of the darl repository. Build with `libdarl` where the linker finds it, such as `swift build -Xlinker -L/path/to/lib`.

## Usage

```swift
import Darl

struct AppConfig: Decodable {
    let port: Int
    let mode: String
}

let config = try Darl.loadFile("app.toml", .init(schema: "app.schema.darl"))
let typed = try Darl.loadText(#"{"port": 80}"#, format: "json", as: AppConfig.self, .init(schemaText: schema))

do {
    _ = try Darl.loadFile("app.toml")
} catch let error as DarlError {
    print(error.diagnostics[0].code) // such as "DRL2001"
}
```

`Darl.Options` also takes `bindings`, `env`, `template`, and `onWarning`, which match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result). A binding is a literal: `["PORT": 8080, "HOST": "example.com"]`.

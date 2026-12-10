# darl for Dart

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as maps with defaults filled in. The package calls `libdarl` through `dart:ffi`, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
dart pub add darl
```

Set `DARL_LIBRARY` to the path of `libdarl` if the system does not find it.

## Usage

```dart
import 'package:darl/darl.dart' as darl;

final config = darl.loadFile('app.toml', schema: 'app.schema.darl');
try {
  darl.loadText('{"port": 80}', format: 'json', schemaText: schema, onWarning: (warning) => print(warning.message));
} on darl.DarlException catch (error) {
  print(error.diagnostics.first.code);
}
```

`DarlException.diagnostics` holds each diagnostic with its code, message, notes, and labels, each label with its file, line, and column. The options `schemaText`, `bindings`, `env`, `template`, and `onWarning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

# darl for PHP

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as arrays with defaults filled in. The package calls `libdarl` through PHP's FFI extension, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
composer require darllang/darl
```

PHP needs the FFI extension, which the command line enables by default. Set `DARL_LIBRARY` to the path of `libdarl` if the system does not find it.

## Usage

```php
use Darl\Darl;
use Darl\DarlException;

$config = Darl::loadFile('app.toml', schema: 'app.schema.darl');

try {
    Darl::loadText('{"port": 80}', format: 'json', schemaText: $schema);
} catch (DarlException $error) {
    echo $error->getDiagnostics()[0]->code;
}
```

`DarlException::getDiagnostics()` holds each diagnostic as a `Darl\Diagnostic`, with its labels as `Darl\Label` objects. The named arguments `schemaText`, `schemaName`, `bindings`, `env`, `template`, and `onWarning` match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

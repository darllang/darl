# darl for Java and Kotlin

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as maps or as your own classes with defaults filled in. The package calls `libdarl` through the Foreign Function and Memory API, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```xml
<dependency>
  <groupId>org.darl-lang</groupId>
  <artifactId>darl</artifactId>
  <version>0.1.0</version>
</dependency>
```

It needs Java 22 or later. Run with `--enable-native-access=ALL-UNNAMED`, and set `DARL_LIBRARY` to the path of `libdarl` if the system does not find it.

## Usage

```java
import org.darl_lang.Darl;
import org.darl_lang.DarlException;
import org.darl_lang.DarlOptions;

record AppConfig(int port, String mode) {}

Map<String, Object> config = Darl.loadFile(Path.of("app.toml"),
    DarlOptions.create().schema(Path.of("app.schema.darl")));
AppConfig typed = Darl.loadText("{\"port\": 80}", "json", AppConfig.class,
    DarlOptions.create().schemaText(schema));

try {
  Darl.loadFile(Path.of("app.toml"), DarlOptions.create());
} catch (DarlException error) {
  error.diagnostics().getFirst().code(); // such as "DRL2001"
}
```

Classes decode with Jackson, and keys the class does not name are skipped. `DarlOptions` also takes `bindings`, `env`, `template`, and `onWarning`, which match the request fields in [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result).

# darl for Perl

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as hashes with defaults filled in. The module calls `libdarl` through FFI::Platypus, the same Rust code as `darl check-config`, so it reports the same diagnostics.

```bash
cpanm Darl
```

Set `DARL_LIBRARY` to the path of `libdarl` if the system does not find it.

## Usage

```perl
use Darl qw(load_file load_text);

my $config = load_file('app.toml', schema => 'app.schema.darl');
load_text('{"port": 80}', format => 'json', schema_text => $schema,
    on_warning => sub { warn $_[0]{message} });
```

A refused configuration dies with a `Darl::Error`, whose `diagnostics` method returns each diagnostic as a hash.

A schema can be a path or text, `${NAME}` holes fill from bindings you pass, and every diagnostic carries its code, message, file, line, and column. See [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result) for every option.

# darl for C and C++

`libdarl` loads configurations written in Darl, JSON, TOML, YAML, or KDL, checks them against a [Darl](https://darl-lang.org) schema, and returns them as JSON with defaults filled in. It is the same Rust code as `darl check-config`, so it reports the same diagnostics, and the C#, Go, Java, OCaml, Ruby, and Swift bindings call it too. `module.modulemap` exposes the header to Swift and Clang modules.

## Usage

```c
#include "darl.h"

char *result = darl_load("{\"config\": {\"path\": \"app.toml\"}}");
/* {"ok": true, "value": {...}, "warnings": []} */
darl_free(result);
```

`example.c` is a complete program. Link with `-ldarl`; `make bindings` builds the library.

`darl_load` takes one JSON request and returns one JSON result, described in [the request and the result](../README.md#the-request-and-the-result).

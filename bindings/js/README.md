# darl for JavaScript and TypeScript

Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them against a [Darl](https://darl-lang.org) schema, and get them back as objects with defaults filled in. The checks run in the same Rust code as `darl check-config`, compiled to WebAssembly, so they report the same diagnostics.

```bash
npm install @darllang/darl
```

## Usage

```js
const darl = require("@darllang/darl");

const config = darl.loadFile("app.toml", { schema: "app.schema.darl" });
const same = darl.load('{"port": 80}', { format: "json", schemaText: schema });
```

`index.d.ts` types every option; `load<T>()` returns `T`. The same package runs on Node.js 18 or later, Bun, and Deno (`import darl from "npm:@darllang/darl"`, with `--allow-read` for `loadFile`).

## Browsers

```js
import { load } from "@darllang/darl/web";

const config = load('{"port": 80}', { format: "json", schemaText: schema });
```

Importing `@darllang/darl/web` fetches the WebAssembly beside it, so `load` is ready once the import resolves; bundlers such as Vite and webpack 5 handle the fetch. A page has no files, so the browser build offers `load` with text but no `loadFile` and no `schema` path.

## Schemas must be passed explicitly

Darl runs as WebAssembly, which reads no files: `loadFile` reads the configuration and the schema for it, but a `#:schema` line or a schema's imports cannot be followed, so pass the schema explicitly.

A schema can be a path or text, `${NAME}` holes fill from bindings you pass, and every diagnostic carries its code, message, file, line, and column. See [the request and the result](https://github.com/darllang/darl/blob/main/bindings/README.md#the-request-and-the-result) for every option.

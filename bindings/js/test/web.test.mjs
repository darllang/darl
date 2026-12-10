// The browser build, run under Deno, which fetches the WebAssembly the way
// a page does. Node's fetch reads no file: URLs, so Node skips this file.

import assert from "node:assert/strict";
import test from "node:test";

import * as darl from "../web.js";

const SCHEMA = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n";

test("load fills defaults", () => {
  const config = darl.load('{"port": 8080}', { format: "json", schemaText: SCHEMA });
  assert.deepEqual(config, { port: 8080, mode: "safe" });
});

test("load reports a violation with its line", () => {
  assert.throws(
    () => darl.load("port = 70000\n", { name: "app.toml", schemaText: SCHEMA }),
    (error) => {
      assert.ok(error instanceof darl.DarlError);
      assert.equal(error.diagnostics[0].code, "DRL2001");
      assert.equal(error.diagnostics[0].labels[0].line, 1);
      assert.match(error.message, /70000/);
      return true;
    },
  );
});

test("bindings keep their types", () => {
  const schema = "name: String = ${NAME}\ncount: Int = ${COUNT}\n";
  const config = darl.load("{}", { format: "json", schemaText: schema, bindings: { NAME: "8", COUNT: 8 } });
  assert.deepEqual(config, { name: "8", count: 8 });
});

test("version is set", () => {
  assert.ok(darl.version().length > 0);
});

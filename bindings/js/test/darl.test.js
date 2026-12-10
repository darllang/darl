"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const darl = require("..");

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
      assert.equal(error.diagnostics[0].labels[0].file, "app.toml");
      assert.match(error.message, /70000/);
      return true;
    },
  );
});

test("loadFile reads the configuration and the schema", () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "darl-"));
  const schema = path.join(directory, "app.schema.darl");
  const config = path.join(directory, "app.yaml");
  fs.writeFileSync(schema, SCHEMA);
  fs.writeFileSync(config, "port: 443\nmode: fast\n");
  assert.deepEqual(darl.loadFile(config, { schema }), { port: 443, mode: "fast" });
  fs.rmSync(directory, { recursive: true });
});

test("bindings keep their types", () => {
  const holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n";
  const config = darl.load("{}", {
    format: "json",
    schemaText: holes,
    bindings: { NAME: "8", COUNT: 8 },
  });
  assert.deepEqual(config, { name: "8", count: 8 });
});

test("version matches the package", () => {
  assert.equal(darl.version(), require("../package.json").version);
});

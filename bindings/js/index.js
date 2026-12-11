// Load configurations written in Darl, JSON, TOML, YAML, or KDL, check
// them against a Darl schema, and get them back as plain objects with
// defaults filled in. Darl runs as WebAssembly, which reads no files, so
// `load` takes text; `loadFile` reads files for it first.

"use strict";

const fs = require("node:fs");
const native = require("./pkg/darl_wasm.js");

/** A configuration Darl refused, or a request it could not carry out. */
class DarlError extends Error {
  /**
   * @param {string} message the diagnostics as text, as `darl` prints them
   * @param {object[]} diagnostics each with `code`, `message`, and `labels`
   */
  constructor(message, diagnostics) {
    super(message);
    this.name = "DarlError";
    this.diagnostics = diagnostics;
  }
}

/** Loads a configuration held as text. See index.d.ts for the options. */
function load(text, options = {}) {
  const config = { text, format: options.format, name: options.name };
  return request(config, options);
}

/**
 * Loads the configuration file at `path`, and the schema file at
 * `options.schema` if given, in the format the file's extension names.
 * A `#:schema` line or a schema's imports name files WebAssembly cannot
 * read, so pass the schema here instead.
 */
function loadFile(path, options = {}) {
  const config = { text: fs.readFileSync(path, "utf8"), name: path };
  return request(config, options);
}

/** This package's version, such as `0.1.0`. */
function version() {
  return native.version();
}

function request(config, options) {
  const body = { config: withoutUndefined(config) };
  if (options.schema !== undefined) {
    body.schema = { text: fs.readFileSync(options.schema, "utf8"), name: options.schema };
  } else if (options.schemaText !== undefined) {
    body.schema = withoutUndefined({ text: options.schemaText, name: options.schemaName });
  }
  if (options.bindings !== undefined) body.bindings = options.bindings;
  if (options.template) body.template = true;
  const result = JSON.parse(native.loadRequest(JSON.stringify(body)));
  if (!result.ok) throw new DarlError(result.error, result.diagnostics);
  for (const warning of result.warnings) options.onWarning?.(warning);
  return result.value;
}

function withoutUndefined(object) {
  return Object.fromEntries(Object.entries(object).filter(([, value]) => value !== undefined));
}

module.exports = { DarlError, load, loadFile, version };

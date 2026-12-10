// Darl for browsers: the same `load` as the Node package, without
// `loadFile`, since a page has no file system. Importing this module
// fetches the WebAssembly next to it, so `load` is ready once the import
// resolves.

import init, { loadRequest, version as nativeVersion } from "./pkg-web/darl_wasm.js";

await init();

/** A configuration Darl refused, or a request it could not carry out. */
export class DarlError extends Error {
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

/** Loads a configuration held as text. See web.d.ts for the options. */
export function load(text, options = {}) {
  const body = { config: withoutUndefined({ text, format: options.format, name: options.name }) };
  if (options.schemaText !== undefined) {
    body.schema = withoutUndefined({ text: options.schemaText, name: options.schemaName });
  }
  if (options.bindings !== undefined) body.bindings = options.bindings;
  if (options.template) body.template = true;
  const result = JSON.parse(loadRequest(JSON.stringify(body)));
  if (!result.ok) throw new DarlError(result.error, result.diagnostics);
  for (const warning of result.warnings) options.onWarning?.(warning);
  return result.value;
}

/** This package's version, such as `0.0.1`. */
export function version() {
  return nativeVersion();
}

function withoutUndefined(object) {
  return Object.fromEntries(Object.entries(object).filter(([, value]) => value !== undefined));
}

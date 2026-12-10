import type { Diagnostic, TextOptions } from "./index.js";

export type { Diagnostic, Label } from "./index.js";

/** Options for configuration text in a browser, where no schema file can be read. */
export type WebOptions = Omit<TextOptions, "schema">;

/** A configuration Darl refused, or a request it could not carry out. */
export class DarlError extends Error {
  diagnostics: Diagnostic[];
}

/** Loads a configuration held as text, with defaults filled in. */
export function load<T = Record<string, unknown>>(text: string, options?: WebOptions): T;

/** This package's version, such as `0.0.1`. */
export function version(): string;

/** A place a diagnostic points at, with lines and columns counted from 1. */
export interface Label {
  file: string;
  line: number;
  column: number;
  end_line: number;
  end_column: number;
  message: string | null;
}

/** One problem Darl found, such as code `DRL2001` for a broken constraint. */
export interface Diagnostic {
  severity: "error" | "warning";
  code: string;
  name: string;
  message: string;
  labels: Label[];
  notes: string[];
}

/** What a load asks for beyond the configuration itself. */
export interface Options {
  /** A schema file; `loadFile` and `load` read it in place of a `#:schema` line. */
  schema?: string;
  /** A schema held as text. */
  schemaText?: string;
  /** What diagnostics show for `schemaText`. */
  schemaName?: string;
  /** Values for `${NAME}` holes. */
  bindings?: Record<string, string | number | boolean | null>;
  /** Read `${...}` in JSON, TOML, YAML, and KDL strings as holes. */
  template?: boolean;
  /** Called with each warning of a load that succeeds. */
  onWarning?: (warning: Diagnostic) => void;
}

/** Options for configuration text. */
export interface TextOptions extends Options {
  /** `darl`, `json`, `toml`, `yaml`, or `kdl`; by default, the one `name`'s extension names, else Darl. */
  format?: string;
  /** What diagnostics show for the text, such as `app.toml`. */
  name?: string;
}

/** A configuration Darl refused, or a request it could not carry out. */
export class DarlError extends Error {
  diagnostics: Diagnostic[];
}

/** Loads a configuration held as text, with defaults filled in. */
export function load<T = Record<string, unknown>>(text: string, options?: TextOptions): T;

/** Loads the configuration file at `path`, in the format its extension names. */
export function loadFile<T = Record<string, unknown>>(path: string, options?: Options): T;

/** This package's version, such as `0.0.1`. */
export function version(): string;

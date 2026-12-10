package org.darl_lang;

import java.nio.file.Path;
import java.util.Map;
import java.util.function.Consumer;

/**
 * What a load asks for beyond the configuration itself. Each setter returns this object, so
 * options chain: {@code DarlOptions.create().schema(path).env()}.
 */
public final class DarlOptions {
  private Path schema;
  private String schemaText;
  private String schemaName;
  private String name;
  private Map<String, ?> bindings;
  private boolean env;
  private boolean template;
  private Consumer<Diagnostic> onWarning;

  private DarlOptions() {}

  /** No options: the configuration's {@code #:schema} line or its own types are the schema. */
  public static DarlOptions create() {
    return new DarlOptions();
  }

  /** Checks against the schema file at {@code path}, in place of the {@code #:schema} line. */
  public DarlOptions schema(Path path) {
    this.schema = path;
    return this;
  }

  /** Checks against a schema held as text. */
  public DarlOptions schemaText(String text) {
    this.schemaText = text;
    return this;
  }

  /** Checks against a schema held as text; {@code name} is what diagnostics show for it. */
  public DarlOptions schemaText(String name, String text) {
    this.schemaName = name;
    this.schemaText = text;
    return this;
  }

  /** What diagnostics show for a configuration held as text. */
  public DarlOptions name(String name) {
    this.name = name;
    return this;
  }

  /** Fills {@code ${NAME}} holes; each value is a string, number, boolean, or null. */
  public DarlOptions bindings(Map<String, ?> values) {
    this.bindings = values;
    return this;
  }

  /** Reads the environment variables the schema claims with {@code @env} and env_prefix. */
  public DarlOptions env() {
    this.env = true;
    return this;
  }

  /** Reads {@code ${...}} in JSON, TOML, YAML, and KDL strings as holes. */
  public DarlOptions template() {
    this.template = true;
    return this;
  }

  /** Receives each warning of a load that succeeds. */
  public DarlOptions onWarning(Consumer<Diagnostic> handler) {
    this.onWarning = handler;
    return this;
  }

  Path schema() {
    return schema;
  }

  String schemaText() {
    return schemaText;
  }

  String schemaName() {
    return schemaName;
  }

  String name() {
    return name;
  }

  Map<String, ?> bindings() {
    return bindings;
  }

  boolean readsEnv() {
    return env;
  }

  boolean readsTemplate() {
    return template;
  }

  Consumer<Diagnostic> onWarning() {
    return onWarning;
  }
}

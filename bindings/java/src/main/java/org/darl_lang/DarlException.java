package org.darl_lang;

import java.util.List;

/**
 * A configuration Darl refused, or a request it could not carry out. The message is the
 * diagnostics as text, as the darl command prints them.
 */
public final class DarlException extends RuntimeException {
  private static final long serialVersionUID = 1L;

  private final transient List<Diagnostic> diagnostics;

  DarlException(String message, List<Diagnostic> diagnostics) {
    super(message);
    this.diagnostics = List.copyOf(diagnostics);
  }

  /** Every diagnostic, errors first as darl orders them. */
  public List<Diagnostic> diagnostics() {
    return diagnostics;
  }
}

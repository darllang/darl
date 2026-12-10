package org.darl_lang;

import com.fasterxml.jackson.annotation.JsonIgnoreProperties;
import com.fasterxml.jackson.annotation.JsonProperty;
import java.util.List;

/** One problem Darl found, pointing at the lines it is about. */
@JsonIgnoreProperties(ignoreUnknown = true)
public record Diagnostic(
    String severity,
    String code,
    String name,
    String message,
    List<String> notes,
    List<Label> labels) {

  /** A place a diagnostic points at, with lines and columns counted from 1. */
  @JsonIgnoreProperties(ignoreUnknown = true)
  public record Label(
      String file,
      int line,
      int column,
      @JsonProperty("end_line") int endLine,
      @JsonProperty("end_column") int endColumn,
      String message) {}
}

using System.Collections.Generic;
using System.Text.Json.Serialization;

namespace DarlLang;

/// <summary>One problem Darl found, pointing at the lines it is about.</summary>
public sealed record DarlDiagnostic(
    [property: JsonPropertyName("severity")] string Severity,
    [property: JsonPropertyName("code")] string Code,
    [property: JsonPropertyName("name")] string Name,
    [property: JsonPropertyName("message")] string Message,
    [property: JsonPropertyName("notes")] IReadOnlyList<string> Notes,
    [property: JsonPropertyName("labels")] IReadOnlyList<DarlLabel> Labels);

/// <summary>A place a diagnostic points at, with lines and columns counted from 1.</summary>
public sealed record DarlLabel(
    [property: JsonPropertyName("file")] string File,
    [property: JsonPropertyName("line")] int Line,
    [property: JsonPropertyName("column")] int Column,
    [property: JsonPropertyName("end_line")] int EndLine,
    [property: JsonPropertyName("end_column")] int EndColumn,
    [property: JsonPropertyName("message")] string? Message);

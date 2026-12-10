using System;
using System.Collections.Generic;

namespace DarlLang;

/// <summary>
/// A configuration Darl refused, or a request it could not carry out. The message is the
/// diagnostics as text, as the darl command prints them.
/// </summary>
public sealed class DarlException : Exception
{
    internal DarlException(string message, IReadOnlyList<DarlDiagnostic> diagnostics)
        : base(message)
    {
        Diagnostics = diagnostics;
    }

    /// <summary>Every diagnostic, errors first as darl orders them.</summary>
    public IReadOnlyList<DarlDiagnostic> Diagnostics { get; }
}

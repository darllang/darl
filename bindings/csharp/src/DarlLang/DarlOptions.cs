using System;
using System.Collections.Generic;

namespace DarlLang;

/// <summary>
/// What a load asks for beyond the configuration itself. Without <see cref="Schema"/> or
/// <see cref="SchemaText"/>, the configuration's <c>#:schema</c> line or its own types are the
/// schema.
/// </summary>
public sealed class DarlOptions
{
    /// <summary>The schema file to check against, in place of the <c>#:schema</c> line.</summary>
    public string? Schema { get; init; }

    /// <summary>A schema held as text to check against.</summary>
    public string? SchemaText { get; init; }

    /// <summary>What diagnostics show for <see cref="SchemaText"/>.</summary>
    public string? SchemaName { get; init; }

    /// <summary>What diagnostics show for a configuration held as text.</summary>
    public string? Name { get; init; }

    /// <summary>Fills <c>${NAME}</c> holes; each value is a string, number, bool, or null.</summary>
    public IReadOnlyDictionary<string, object?>? Bindings { get; init; }

    /// <summary>Reads the environment variables the schema claims with <c>@env</c> and env_prefix.</summary>
    public bool Env { get; init; }

    /// <summary>Reads <c>${...}</c> in JSON, TOML, YAML, and KDL strings as holes.</summary>
    public bool Template { get; init; }

    /// <summary>Receives each warning of a load that succeeds.</summary>
    public Action<DarlDiagnostic>? OnWarning { get; init; }
}

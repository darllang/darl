using System;
using System.Collections.Generic;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace DarlLang;

/// <summary>
/// Loads configurations written in Darl, JSON, TOML, YAML, or KDL, checks them against a Darl
/// schema, and returns them with defaults filled in, as JSON nodes or as your own types.
/// </summary>
/// <remarks>
/// It calls the darl C library, found at <c>DARL_LIBRARY</c> or by the system's usual library
/// search.
/// </remarks>
public static partial class Darl
{
    private const string Library = "darl";
    private const string LibraryVariable = "DARL_LIBRARY";

    // Configuration keys such as "port" fill properties such as Port.
    private static readonly JsonSerializerOptions TypedOptions = new()
    {
        PropertyNameCaseInsensitive = true,
    };

    static Darl()
    {
        NativeLibrary.SetDllImportResolver(typeof(Darl).Assembly, ResolveLibrary);
    }

    /// <summary>Loads the configuration file at <paramref name="path"/>, in the format its extension names.</summary>
    public static JsonNode LoadFile(string path, DarlOptions? options = null) =>
        Request(new JsonObject { ["path"] = path }, options ?? new DarlOptions());

    /// <summary>Loads the configuration file at <paramref name="path"/> and decodes it into <typeparamref name="T"/>.</summary>
    public static T LoadFile<T>(string path, DarlOptions? options = null) =>
        Decode<T>(LoadFile(path, options));

    /// <summary>
    /// Loads a configuration held as text, in <paramref name="format"/>: "darl", "json", "toml",
    /// "yaml", or "kdl".
    /// </summary>
    public static JsonNode LoadText(string text, string format, DarlOptions? options = null)
    {
        options ??= new DarlOptions();
        var config = new JsonObject { ["text"] = text, ["format"] = format };
        if (options.Name is not null)
        {
            config["name"] = options.Name;
        }
        return Request(config, options);
    }

    /// <summary>Loads a configuration held as text and decodes it into <typeparamref name="T"/>.</summary>
    public static T LoadText<T>(string text, string format, DarlOptions? options = null) =>
        Decode<T>(LoadText(text, format, options));

    /// <summary>The darl library's version, such as "0.1.0".</summary>
    public static string Version =>
        Marshal.PtrToStringUTF8(NativeVersion()) ?? throw new InvalidOperationException("darl: darl_version returned null");

    private static T Decode<T>(JsonNode value) =>
        value.Deserialize<T>(TypedOptions) ?? throw new JsonException($"darl: the configuration decodes to null as {typeof(T)}");

    private static JsonNode Request(JsonObject config, DarlOptions options)
    {
        var body = new JsonObject { ["config"] = config };
        if (options.Schema is not null)
        {
            body["schema"] = new JsonObject { ["path"] = options.Schema };
        }
        else if (options.SchemaText is not null)
        {
            var schema = new JsonObject { ["text"] = options.SchemaText };
            if (options.SchemaName is not null)
            {
                schema["name"] = options.SchemaName;
            }
            body["schema"] = schema;
        }
        if (options.Bindings is not null)
        {
            body["bindings"] = JsonSerializer.SerializeToNode(options.Bindings);
        }
        if (options.Env)
        {
            body["env"] = true;
        }
        if (options.Template)
        {
            body["template"] = true;
        }

        var result = JsonNode.Parse(Call(body.ToJsonString()))?.AsObject()
            ?? throw new InvalidOperationException("darl: the result is null");
        if (result["ok"]?.GetValue<bool>() != true)
        {
            throw new DarlException(
                result["error"]?.GetValue<string>() ?? "",
                result["diagnostics"].Deserialize<List<DarlDiagnostic>>() ?? []);
        }
        if (options.OnWarning is not null)
        {
            foreach (var warning in result["warnings"].Deserialize<List<DarlDiagnostic>>() ?? [])
            {
                options.OnWarning(warning);
            }
        }
        return result["value"] ?? throw new InvalidOperationException("darl: the result holds no value");
    }

    // Passes the JSON request to the C library and returns its result.
    private static string Call(string requestJson)
    {
        var result = NativeLoad(requestJson);
        try
        {
            return Marshal.PtrToStringUTF8(result) ?? throw new InvalidOperationException("darl: darl_load returned null");
        }
        finally
        {
            NativeFree(result);
        }
    }

    private static IntPtr ResolveLibrary(string name, Assembly assembly, DllImportSearchPath? searchPath)
    {
        var path = Environment.GetEnvironmentVariable(LibraryVariable);
        return name == Library && !string.IsNullOrEmpty(path) ? NativeLibrary.Load(path) : IntPtr.Zero;
    }

    [LibraryImport(Library, EntryPoint = "darl_load", StringMarshalling = StringMarshalling.Utf8)]
    private static partial IntPtr NativeLoad(string request);

    [LibraryImport(Library, EntryPoint = "darl_free")]
    private static partial void NativeFree(IntPtr result);

    [LibraryImport(Library, EntryPoint = "darl_version")]
    private static partial IntPtr NativeVersion();
}

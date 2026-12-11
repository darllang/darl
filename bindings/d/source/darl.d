/**
 * Loads configurations written in Darl, JSON, TOML, YAML, or KDL, checks
 * them against a Darl schema, and returns them as `JSONValue`s with
 * defaults filled in. It calls the darl C library, linked as `-ldarl`.
 *
 * ---
 * Options options = { schema: "app.schema.darl" };
 * JSONValue config = loadFile("app.toml", options);
 * long port = config["port"].integer;
 * ---
 */
module darl;

import std.json : JSONType, JSONValue, parseJSON;
import std.string : fromStringz, toStringz;

private extern (C) nothrow @nogc
{
    char* darl_load(const(char)* request);
    void darl_free(char* result);
    const(char)* darl_version();
}

/// A place a `Diagnostic` points at, with lines and columns counted from 1.
struct Label
{
    string file;
    long line;
    long column;
    long endLine;
    long endColumn;
    /// Null when the label has no message.
    string message;
}

/// One problem Darl found, pointing at the lines it is about.
struct Diagnostic
{
    string severity;
    string code;
    string name;
    string message;
    string[] notes;
    Label[] labels;
}

/**
 * A configuration Darl refused, or a request it could not carry out. The
 * message is the diagnostics as text, as the darl command prints them.
 */
class DarlException : Exception
{
    Diagnostic[] diagnostics;

    this(string message, Diagnostic[] diagnostics,
        string file = __FILE__, size_t line = __LINE__) @safe pure nothrow
    {
        super(message, file, line);
        this.diagnostics = diagnostics;
    }
}

/// What a load asks for beyond the configuration itself.
struct Options
{
    /// A schema file. Without it or `schemaText`, the configuration's
    /// `#:schema` line or its own types are the schema.
    string schema;
    /// A schema held as text, and the name diagnostics show for it.
    string schemaText;
    string schemaName;
    /// Values for `${NAME}` holes; a string stays a string.
    JSONValue[string] bindings;
    /// Read the environment variables the schema claims.
    bool env;
    /// Read `${...}` in JSON, TOML, YAML, and KDL strings as holes.
    bool template_;
    /// Called with each warning of a configuration Darl accepted.
    void delegate(Diagnostic) onWarning;
}

/// Loads the configuration file at `path`, in the format its extension names.
JSONValue loadFile(string path, Options options = Options.init)
{
    JSONValue config = ["path": path];
    return request(config, options);
}

/**
 * Loads a configuration held as text, in `format` ("darl", "json", "toml",
 * "yaml", or "kdl"), else the format `name` names, else Darl. `name` is
 * what diagnostics show for the text.
 */
JSONValue loadText(string text, string format = null, string name = null,
    Options options = Options.init)
{
    JSONValue config = ["text": text];
    if (format !is null)
        config["format"] = format;
    if (name !is null)
        config["name"] = name;
    return request(config, options);
}

/// The darl library's version, such as "0.1.0".
string libraryVersion()
{
    return darl_version().fromStringz.idup;
}

private JSONValue request(JSONValue config, Options options)
{
    JSONValue requestBody = ["config": config];
    if (options.schema !is null)
        requestBody["schema"] = ["path": options.schema];
    else if (options.schemaText !is null)
    {
        JSONValue source = ["text": options.schemaText];
        if (options.schemaName !is null)
            source["name"] = options.schemaName;
        requestBody["schema"] = source;
    }
    if (options.bindings.length > 0)
        requestBody["bindings"] = options.bindings;
    if (options.env)
        requestBody["env"] = true;
    if (options.template_)
        requestBody["template"] = true;

    JSONValue result = parseJSON(call(requestBody.toString));
    if (!result["ok"].boolean)
        throw new DarlException(result["error"].str, diagnosticsAt(result, "diagnostics"));
    if (options.onWarning !is null)
        foreach (warning; diagnosticsAt(result, "warnings"))
            options.onWarning(warning);
    return result["value"];
}

/// Passes the JSON request to the C library and returns its result.
private string call(string requestJson)
{
    char* result = darl_load(requestJson.toStringz);
    scope (exit)
        darl_free(result);
    return result.fromStringz.idup;
}

private Diagnostic[] diagnosticsAt(JSONValue result, string key)
{
    const found = key in result;
    if (found is null)
        return null;
    Diagnostic[] diagnostics;
    foreach (item; found.array)
        diagnostics ~= toDiagnostic(item);
    return diagnostics;
}

private Diagnostic toDiagnostic(JSONValue item)
{
    Diagnostic diagnostic = {
        severity: item["severity"].str,
        code: item["code"].str,
        name: item["name"].str,
        message: item["message"].str,
    };
    if (auto notes = "notes" in item)
        foreach (note; notes.array)
            diagnostic.notes ~= note.str;
    if (auto labels = "labels" in item)
        foreach (label; labels.array)
            diagnostic.labels ~= toLabel(label);
    return diagnostic;
}

private Label toLabel(JSONValue item)
{
    Label label = {
        file: item["file"].str,
        line: item["line"].integer,
        column: item["column"].integer,
        endLine: item["end_line"].integer,
        endColumn: item["end_column"].integer,
    };
    if (auto message = "message" in item)
        if (message.type == JSONType.string)
            label.message = message.str;
    return label;
}

version (unittest)
{
    private enum testSchema = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n";

    private Options withSchema(string text)
    {
        Options options = {schemaText: text};
        return options;
    }
}

/// Defaults are filled in.
unittest
{
    auto config = loadText(`{"port": 8080}`, "json", null, withSchema(testSchema));
    assert(config == parseJSON(`{"port": 8080, "mode": "safe"}`));
}

/// A violation is reported with its code, line, and message.
unittest
{
    import std.algorithm.searching : canFind;
    import std.exception : collectException;

    auto error = collectException!DarlException(
        loadText("port = 70000\n", "toml", null, withSchema(testSchema)));
    assert(error !is null);
    assert(error.diagnostics[0].code == "DRL2001");
    assert(error.diagnostics[0].labels[0].line == 1);
    assert(error.msg.canFind("70000"));
}

/// A file follows its #:schema line.
unittest
{
    import std.file : mkdirRecurse, rmdirRecurse, tempDir, write;
    import std.path : buildPath;
    import std.uuid : randomUUID;

    auto dir = buildPath(tempDir, "darl-" ~ randomUUID.toString);
    mkdirRecurse(dir);
    scope (exit)
        rmdirRecurse(dir);
    write(buildPath(dir, "app.schema.darl"), testSchema);
    auto path = buildPath(dir, "app.darl");
    write(path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n");
    assert(loadFile(path) == parseJSON(`{"port": 443, "mode": "fast"}`));
}

/// Bindings keep their types.
unittest
{
    auto options = withSchema("name: String = ${NAME}\ncount: Int = ${COUNT}\n");
    options.bindings = ["NAME": JSONValue("8"), "COUNT": JSONValue(8)];
    auto config = loadText("{}", "json", null, options);
    assert(config == parseJSON(`{"name": "8", "count": 8}`));
}

/// The library has a version.
unittest
{
    assert(libraryVersion().length > 0);
}

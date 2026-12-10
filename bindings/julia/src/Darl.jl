"""
Darl loads configurations written in Darl, JSON, TOML, YAML, or KDL, checks
them against a Darl schema, and returns them as dictionaries with defaults
filled in. It calls the darl C library, found at `DARL_LIBRARY` or by the
system's usual library search.

```julia
config = Darl.load_file("app.toml"; schema = "app.schema.darl")
config["port"]
```
"""
module Darl

using JSON3: JSON3
using Libdl: Libdl

export DarlError

"""Where a diagnostic points: a span in a configuration or schema file."""
struct Label
    file::String
    line::Int
    column::Int
    end_line::Int
    end_column::Int
    message::Union{String,Nothing}
end

"""One error or warning, in the shape `darl check-config --format json` prints."""
struct Diagnostic
    severity::String
    code::String
    name::String
    message::String
    notes::Vector{String}
    labels::Vector{Label}
end

"""
A configuration Darl refused, or a request it could not carry out. The
message is the diagnostics as text, as the darl command prints them.
"""
struct DarlError <: Exception
    message::String
    diagnostics::Vector{Diagnostic}
end

Base.showerror(io::IO, error::DarlError) = print(io, "DarlError: ", error.message)

"""
    load_file(path; schema, schema_text, schema_name, bindings, env, template, on_warning)

Loads the configuration file at `path`. The schema is the file at `schema`,
or `schema_text` named `schema_name`, or else the configuration's `#:schema`
line. `bindings` fill `\${NAME}` holes, `env = true` reads the environment
variables the schema claims, and `template = true` reads `\${...}` in JSON,
TOML, YAML, and KDL strings as holes. `on_warning` is called with each
warning [`Diagnostic`](@ref). Throws [`DarlError`](@ref) when Darl refuses
the configuration.
"""
load_file(path::AbstractString; options...) = request(Dict{String,Any}("path" => path); options...)

"""
    load_text(text; format, name, options...)

Loads a configuration held as `text`, in `format`: "darl", "json", "toml",
"yaml", or "kdl"; `name` is what diagnostics show for it. The other options
are those of [`load_file`](@ref).
"""
function load_text(
    text::AbstractString;
    format::Union{AbstractString,Nothing} = nothing,
    name::Union{AbstractString,Nothing} = nothing,
    options...,
)
    config = compact(Dict{String,Any}("text" => text, "format" => format, "name" => name))
    return request(config; options...)
end

"""The darl library's version, such as "0.0.1"."""
version() = unsafe_string(ccall(native().version, Cstring, ()))

function request(
    config::Dict{String,Any};
    schema::Union{AbstractString,Nothing} = nothing,
    schema_text::Union{AbstractString,Nothing} = nothing,
    schema_name::Union{AbstractString,Nothing} = nothing,
    bindings::Union{AbstractDict,Nothing} = nothing,
    env::Bool = false,
    template::Bool = false,
    on_warning::Union{Function,Nothing} = nothing,
)
    body = Dict{String,Any}("config" => config)
    if schema !== nothing
        body["schema"] = Dict("path" => schema)
    elseif schema_text !== nothing
        body["schema"] = compact(Dict{String,Any}("text" => schema_text, "name" => schema_name))
    end
    bindings === nothing || (body["bindings"] = bindings)
    env && (body["env"] = true)
    template && (body["template"] = true)
    result = JSON3.read(call(JSON3.write(body)), Dict{String,Any})
    result["ok"] === true || throw(DarlError(result["error"], diagnostics(result["diagnostics"])))
    if on_warning !== nothing
        foreach(on_warning, diagnostics(result["warnings"]))
    end
    return result["value"]
end

compact(dict::Dict{String,Any}) = filter(entry -> entry.second !== nothing, dict)

diagnostics(json) = [diagnostic(entry) for entry in json]

diagnostic(json) = Diagnostic(
    json["severity"],
    json["code"],
    json["name"],
    json["message"],
    collect(String, json["notes"]),
    [label(entry) for entry in json["labels"]],
)

label(json) = Label(
    json["file"],
    json["line"],
    json["column"],
    json["end_line"],
    json["end_column"],
    json["message"],
)

"""Passes the JSON request to the C library and returns its result."""
function call(request_json::String)
    functions = native()
    result = ccall(functions.load, Ptr{UInt8}, (Cstring,), request_json)
    try
        return unsafe_string(result)
    finally
        ccall(functions.free, Cvoid, (Ptr{UInt8},), result)
    end
end

const NATIVE = Ref{Union{NamedTuple,Nothing}}(nothing)
const NATIVE_LOCK = ReentrantLock()

"""The C library's three functions, opened on first use."""
function native()
    lock(NATIVE_LOCK) do
        if NATIVE[] === nothing
            handle = Libdl.dlopen(get(ENV, "DARL_LIBRARY", "libdarl"))
            NATIVE[] = (
                load = Libdl.dlsym(handle, :darl_load),
                free = Libdl.dlsym(handle, :darl_free),
                version = Libdl.dlsym(handle, :darl_version),
            )
        end
        return NATIVE[]
    end
end

end

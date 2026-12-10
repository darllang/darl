## Darl loads configurations written in Darl, JSON, TOML, YAML, or KDL,
## checks them against a Darl schema, and returns them as `JsonNode` values
## with defaults filled in. It calls the darl C library, found at
## `DARL_LIBRARY` or by the system's usual library search.
##
## .. code-block:: nim
##   let config = loadFile("app.toml", schema = "app.schema.darl")
##   echo config["port"].getInt

import std/[dynlib, json, os]

type
  Label* = object
    ## A span of a file that a diagnostic points at.
    file*: string
    line*, column*, endLine*, endColumn*: int
    message*: string

  Diagnostic* = object
    ## One finding, in the shape `darl check-config --format json` prints.
    severity*, code*, name*, message*: string
    notes*: seq[string]
    labels*: seq[Label]

  DarlError* = object of CatchableError
    ## A configuration Darl refused, or a request it could not carry out.
    ## The message is the diagnostics as text, as the darl command prints
    ## them.
    diagnostics*: seq[Diagnostic]

  WarningHandler* = proc (warning: Diagnostic)
    ## Called with each warning of a configuration Darl accepted.

  LoadProc = proc (request: cstring): cstring {.cdecl, gcsafe.}
  FreeProc = proc (result: cstring) {.cdecl, gcsafe.}
  VersionProc = proc (): cstring {.cdecl, gcsafe.}

  Native = object
    load: LoadProc
    free: FreeProc
    version: VersionProc

const defaultLibrary =
  when defined(windows): "darl.dll"
  elif defined(macosx): "libdarl.dylib"
  else: "libdarl.so"

var native: Native

proc symbol(handle: LibHandle, name: string): pointer =
  result = handle.symAddr(name)
  if result.isNil:
    raise newException(LibraryError, "libdarl has no symbol " & name)

proc library(): Native =
  ## Opens libdarl once, at `DARL_LIBRARY` or by its usual name.
  if native.load.isNil:
    let path = getEnv("DARL_LIBRARY", defaultLibrary)
    let handle = loadLib(path)
    if handle.isNil:
      raise newException(LibraryError, "cannot open " & path)
    native = Native(
      load: cast[LoadProc](handle.symbol("darl_load")),
      free: cast[FreeProc](handle.symbol("darl_free")),
      version: cast[VersionProc](handle.symbol("darl_version")))
  native

proc call(request: string): string =
  ## Passes the JSON request to the C library and returns its result.
  let lib = library()
  let raw = lib.load(request.cstring)
  try:
    result = $raw
  finally:
    lib.free(raw)

proc toLabel(node: JsonNode): Label =
  Label(
    file: node{"file"}.getStr,
    line: node{"line"}.getInt,
    column: node{"column"}.getInt,
    endLine: node{"end_line"}.getInt,
    endColumn: node{"end_column"}.getInt,
    message: node{"message"}.getStr)

proc toDiagnostic(node: JsonNode): Diagnostic =
  result = Diagnostic(
    severity: node{"severity"}.getStr,
    code: node{"code"}.getStr,
    name: node{"name"}.getStr,
    message: node{"message"}.getStr)
  for note in node{"notes"}.getElems:
    result.notes.add note.getStr
  for label in node{"labels"}.getElems:
    result.labels.add label.toLabel

proc schemaSource(schema, schemaText, schemaName: string): JsonNode =
  if schema.len > 0:
    return %*{"path": schema}
  if schemaText.len > 0:
    result = %*{"text": schemaText}
    if schemaName.len > 0:
      result["name"] = %schemaName

proc request(config: JsonNode, schema, schemaText, schemaName: string,
             bindings: JsonNode, env, templated: bool,
             onWarning: WarningHandler): JsonNode =
  let body = %*{"config": config}
  let source = schemaSource(schema, schemaText, schemaName)
  if not source.isNil:
    body["schema"] = source
  if not bindings.isNil:
    body["bindings"] = bindings
  if env:
    body["env"] = %true
  if templated:
    body["template"] = %true
  let reply = parseJson(call($body))
  if not reply{"ok"}.getBool:
    let error = newException(DarlError, reply{"error"}.getStr)
    for diagnostic in reply{"diagnostics"}.getElems:
      error.diagnostics.add diagnostic.toDiagnostic
    raise error
  if not onWarning.isNil:
    for warning in reply{"warnings"}.getElems:
      onWarning(warning.toDiagnostic)
  reply["value"]

proc loadFile*(path: string, schema = "", schemaText = "", schemaName = "",
               bindings: JsonNode = nil, env = false, templated = false,
               onWarning: WarningHandler = nil): JsonNode =
  ## Loads the configuration file at `path`, in the format its extension
  ## names. Without `schema` or `schemaText`, the file's `#:schema` line or
  ## its own types are the schema. `bindings` is a JSON object of hole
  ## names to values; `templated` reads `${...}` in strings as holes.
  ## Raises `DarlError` when Darl refuses the configuration.
  request(%*{"path": path}, schema, schemaText, schemaName, bindings, env,
          templated, onWarning)

proc loadText*(text: string, format = "", name = "", schema = "",
               schemaText = "", schemaName = "", bindings: JsonNode = nil,
               env = false, templated = false,
               onWarning: WarningHandler = nil): JsonNode =
  ## Loads a configuration held as text, in `format` "darl", "json",
  ## "toml", "yaml", or "kdl"; `name` is what diagnostics show for it.
  ## Raises `DarlError` when Darl refuses the configuration.
  let config = %*{"text": text}
  if format.len > 0:
    config["format"] = %format
  if name.len > 0:
    config["name"] = %name
  request(config, schema, schemaText, schemaName, bindings, env, templated,
          onWarning)

proc version*(): string =
  ## The darl library's version, such as "0.0.1".
  $library().version()

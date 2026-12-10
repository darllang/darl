--- Darl loads configurations written in Darl, JSON, TOML, YAML, or KDL,
-- checks them against a Darl schema, and returns them as Lua tables with
-- defaults filled in. It calls the darl C library through the darl.core
-- module and reads JSON with dkjson.
--
--   local config, err = darl.load_file("app.toml", { schema = "app.schema.darl" })
--   if not config then print(err.diagnostics[1].code) end

local core = require("darl.core")
local json = require("dkjson")

local darl = {}

--- Stands for JSON null: in bindings passed in, and in values read back,
-- where a plain nil would drop the key.
darl.null = json.null

local function schema_source(options)
  if options.schema then
    return { path = tostring(options.schema) }
  end
  if options.schema_text then
    return { text = options.schema_text, name = options.schema_name }
  end
  return nil
end

-- Copies holes into a table dkjson writes as an object even when empty.
local function bindings_object(bindings)
  if not bindings then
    return nil
  end
  local copy = setmetatable({}, { __jsontype = "object" })
  for name, hole in pairs(bindings) do
    copy[name] = hole
  end
  return copy
end

-- Sends the request and returns the value, or nil and an error table with
-- message and diagnostics, as the darl command prints and reports them.
local function request(config, options)
  options = options or {}
  local body = {
    config = config,
    schema = schema_source(options),
    bindings = bindings_object(options.bindings),
    env = options.env and true or nil,
    template = options.template and true or nil,
  }
  local result, _, decode_error = json.decode(core.load(json.encode(body)), 1, json.null)
  if not result then
    error("darl: unreadable result: " .. tostring(decode_error))
  end
  if not result.ok then
    return nil, { message = result.error, diagnostics = result.diagnostics }
  end
  if options.on_warning then
    for _, warning in ipairs(result.warnings) do
      options.on_warning(warning)
    end
  end
  return result.value
end

--- Loads the configuration file at path, in the format its extension
-- names. Without schema or schema_text in options, the file's #:schema
-- line or its own types are the schema.
function darl.load_file(path, options)
  return request({ path = tostring(path) }, options)
end

--- Loads a configuration held as text. options.format is "darl", "json",
-- "toml", "yaml", or "kdl"; options.name is what diagnostics show for it.
function darl.load_text(text, options)
  options = options or {}
  return request({ text = text, format = options.format, name = options.name }, options)
end

--- The darl library's version, such as "0.0.1".
function darl.version()
  return core.version()
end

return darl

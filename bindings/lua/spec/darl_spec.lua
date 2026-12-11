local darl = require("darl")

local SCHEMA = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

local function write_file(path, text)
  local file = assert(io.open(path, "w"))
  file:write(text)
  file:close()
end

describe("darl", function()
  it("fills defaults in a text configuration", function()
    local config = darl.load_text('{"port": 8080}', { format = "json", schema_text = SCHEMA })
    assert.are.same({ port = 8080, mode = "safe" }, config)
  end)

  it("reports a violation", function()
    local config, err = darl.load_text("port = 70000\n", { format = "toml", schema_text = SCHEMA })
    assert.is_nil(config)
    local diagnostic = err.diagnostics[1]
    assert.are.equal("DRL2001", diagnostic.code)
    assert.are.equal(1, diagnostic.labels[1].line)
    assert.truthy(err.message:find("70000", 1, true))
  end)

  it("follows a file's schema line", function()
    local dir = os.tmpname()
    os.remove(dir)
    assert(os.execute("mkdir " .. dir))
    finally(function()
      os.execute("rm -rf " .. dir)
    end)
    write_file(dir .. "/app.schema.darl", SCHEMA)
    local path = dir .. "/app.darl"
    write_file(path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n")
    assert.are.same({ port = 443, mode = "fast" }, darl.load_file(path))
  end)

  it("keeps the types of bindings", function()
    local holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n"
    local config = darl.load_text("{}", {
      format = "json",
      schema_text = holes,
      bindings = { NAME = "8", COUNT = 8 },
    })
    assert.are.same({ name = "8", count = 8 }, config)
    if math.type then
      assert.are.equal("integer", math.type(config.count))
    end
  end)

  it("has a version", function()
    assert.are_not.equal("", darl.version())
  end)
end)

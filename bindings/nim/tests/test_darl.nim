import std/[json, os, strutils, tempfiles, unittest]
import darl

const schema = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

suite "darl":
  test "load text fills defaults":
    let config = loadText("""{"port": 8080}""", format = "json", schemaText = schema)
    check config == %*{"port": 8080, "mode": "safe"}

  test "load text reports a violation":
    try:
      discard loadText("port = 70000\n", format = "toml", schemaText = schema)
      fail()
    except DarlError as error:
      let diagnostic = error.diagnostics[0]
      check diagnostic.code == "DRL2001"
      check diagnostic.labels[0].line == 1
      check "70000" in error.msg

  test "load file follows the schema line":
    let dir = createTempDir("darl", "")
    defer: removeDir(dir)
    writeFile(dir / "app.schema.darl", schema)
    writeFile(dir / "app.darl", "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n")
    check loadFile(dir / "app.darl") == %*{"port": 443, "mode": "fast"}

  test "bindings keep their types":
    let holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n"
    let config = loadText("{}", format = "json", schemaText = holes,
                          bindings = %*{"NAME": "8", "COUNT": 8})
    check config == %*{"name": "8", "count": 8}
    check config["count"].kind == JInt

  test "version is set":
    check version().len > 0

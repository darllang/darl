rockspec_format = "3.0"
package = "darl"
version = "0.0.1-1"
source = {
  url = "git+https://github.com/darllang/darl.git",
  dir = "darl/bindings/lua",
}
description = {
  summary = "Load and check Darl, JSON, TOML, YAML, and KDL configurations",
  detailed = "Lua bindings for Darl, a typed configuration language, through the darl C library.",
  homepage = "https://darl-lang.org",
  license = "MIT OR Apache-2.0",
}
dependencies = {
  "lua >= 5.1",
  "dkjson >= 2.5",
}
external_dependencies = {
  DARL = { header = "darl.h", library = "darl" },
}
build = {
  type = "builtin",
  modules = {
    darl = "darl.lua",
    ["darl.core"] = {
      sources = { "darl.c" },
      libraries = { "darl" },
      incdirs = { "$(DARL_INCDIR)" },
      libdirs = { "$(DARL_LIBDIR)" },
    },
  },
}
test_dependencies = {
  "busted >= 2.0",
}
test = {
  type = "busted",
}

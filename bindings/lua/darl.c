/*
 * darl.c: the darl.core module, which passes Lua strings to the darl C
 * library and back. darl.lua encodes the request and decodes the result.
 */

#include <lauxlib.h>
#include <lua.h>

#include "darl.h"

/* Pushes the C string passed as argument 1. Run under lua_pcall so
 * that a memory error cannot skip darl_free. */
static int push_result(lua_State *L) {
  lua_pushstring(L, (const char *)lua_touserdata(L, 1));
  return 1;
}

/* Carries out the JSON request and returns the JSON result as a string. */
static int core_load(lua_State *L) {
  const char *request = luaL_checkstring(L, 1);
  char *raw = darl_load(request);
  lua_pushcfunction(L, push_result);
  lua_pushlightuserdata(L, raw);
  int status = lua_pcall(L, 1, 1, 0);
  darl_free(raw);
  if (status != 0) {
    return lua_error(L);
  }
  return 1;
}

/* The darl library's version, such as "0.0.1". */
static int core_version(lua_State *L) {
  lua_pushstring(L, darl_version());
  return 1;
}

static const luaL_Reg core_functions[] = {
    {"load", core_load},
    {"version", core_version},
    {NULL, NULL},
};

int luaopen_darl_core(lua_State *L) {
#if LUA_VERSION_NUM >= 502
  luaL_newlib(L, core_functions);
#else
  lua_newtable(L);
  luaL_register(L, NULL, core_functions);
#endif
  return 1;
}

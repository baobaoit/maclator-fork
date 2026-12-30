// The Lua interpreter, reduced to running one file.
#include <stdio.h>
#include "lauxlib.h"
#include "lua.h"
#include "lualib.h"

int main(int argc, char **argv) {
    lua_State *L = luaL_newstate();
    luaL_openlibs(L);
    if (argc != 2 || luaL_dofile(L, argv[1])) {
        puts(argc == 2 ? lua_tostring(L, -1) : "usage: lua FILE");
        return 1;
    }
    return 0;
}

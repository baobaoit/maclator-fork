# Test programs, each for arm64 Linux (static) and for this machine: `make OUT=dir`. The two must print the same.
OUT ?= build
CROSS ?= aarch64-linux-gnu-gcc
PROGRAMS = kernels zlib sqlite lua
# Without -ffp-contract=off only arm64 would use fused multiply-adds, and round differently.
FLAGS = -O2 -w -ffp-contract=off

all: $(foreach p,$(PROGRAMS),$(OUT)/$(p).arm $(OUT)/$(p).native)

# Where Cargo put the sources that ../programs/Cargo.toml names.
$(OUT)/sources.mk: Makefile ../programs/Cargo.toml ../programs/Cargo.lock
	@mkdir -p $(OUT)
	@MAKEFLAGS= cargo metadata --locked --format-version 1 --manifest-path ../programs/Cargo.toml | python3 -c 'import glob, json, os, sys; \
	d = {p["name"]: os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"]}; \
	print("SQLITE =", d["libsqlite3-sys"] + "/sqlite3"); print("ZLIB =", d["libz-sys"] + "/src/zlib"); \
	print("LUA =", glob.glob(d["lua-src"] + "/lua-5.4.*")[0])' > $@.new && mv $@.new $@
include $(OUT)/sources.mk

SOURCES_kernels = kernels.c
SOURCES_zlib = zlib.c $(filter-out $(ZLIB)/gz%,$(wildcard $(ZLIB)/*.c))
SOURCES_sqlite = sqlite.c $(SQLITE)/sqlite3.c
SOURCES_lua = lua.c $(filter-out $(LUA)/lua.c $(LUA)/luac.c,$(wildcard $(LUA)/*.c))
FLAGS_zlib = -I$(ZLIB)
FLAGS_sqlite = -I$(SQLITE) -DSQLITE_THREADSAFE=0 -DSQLITE_OMIT_LOAD_EXTENSION
FLAGS_lua = -I$(LUA) -DLUA_USE_POSIX

.SECONDEXPANSION:
$(OUT)/%.arm: $$(SOURCES_$$*)
	@echo "building $(@F)"
	@$(CROSS) $(FLAGS) -static -march=armv8.2-a $(FLAGS_$*) $^ -o $@ -lm
$(OUT)/%.native: $$(SOURCES_$$*)
	@echo "building $(@F)"
	@$(CC) $(FLAGS) $(FLAGS_$*) $^ -o $@ -lm

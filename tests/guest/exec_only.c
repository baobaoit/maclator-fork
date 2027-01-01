// Code in pages that may be executed but not read, which JavaScriptCore (WebKit) uses for part of its JIT.
// Each way of asking for such a page is its own case; the code is replaced once, after it has run often enough
// to be translated.
//   exec_only          all cases, each in a child process
//   exec_only NAME     one case, in this process
#include <libkern/OSCacheControl.h>
#include <mach/mach.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

enum { SIZE = 0x4000 };
typedef int (*function)(void);

static int by_mprotect(void *p) { return mprotect(p, SIZE, PROT_EXEC); }
static int by_vm_protect(void *p) { return vm_protect(mach_task_self(), (vm_address_t)p, SIZE, 0, VM_PROT_EXECUTE); }
// Readable and writable are taken away first, so the host has to look at the new protection.
static int by_vm_protect_from_none(void *p) {
  return vm_protect(mach_task_self(), (vm_address_t)p, SIZE, 0, VM_PROT_NONE) || by_vm_protect(p);
}
static int by_read_execute(void *p) {
  return vm_protect(mach_task_self(), (vm_address_t)p, SIZE, 0, VM_PROT_READ | VM_PROT_EXECUTE);
}

static const struct {
  const char *name;
  int (*protect)(void *);
  int vm_map; // allocate with vm_map, execute-only from the start
} cases[] = {
  {"mprotect", by_mprotect, 0},
  {"vm_protect", by_vm_protect, 0},
  {"vm_protect_from_none", by_vm_protect_from_none, 0},
  {"vm_protect_read_execute", by_read_execute, 0},
  {"vm_map", by_vm_protect_from_none, 1},
};
enum { CASES = sizeof cases / sizeof *cases };

static int write_code(void *p, unsigned value) {
  if (mprotect(p, SIZE, PROT_READ | PROT_WRITE)) return perror("mprotect read+write"), 1;
  unsigned code[] = {0x52800000 | value << 5, 0xd65f03c0}; // mov w0, #value; ret
  memcpy(p, code, sizeof code);
  sys_icache_invalidate(p, sizeof code);
  return 0;
}

static int run(int i) {
  void *p = 0;
  if (cases[i].vm_map) {
    vm_address_t a = 0;
    if (vm_map(mach_task_self(), &a, SIZE, SIZE - 1, VM_FLAGS_ANYWHERE, 0, 0, 0, VM_PROT_EXECUTE, VM_PROT_ALL, VM_INHERIT_DEFAULT))
      return puts("vm_map failed"), 1;
    p = (void *)a;
  } else if ((p = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE, -1, 0)) == MAP_FAILED) {
    return perror("mmap"), 1;
  }
  for (unsigned value = 7; value < 9; value++) {
    if (write_code(p, value)) return 1;
    int error = cases[i].protect(p);
    if (error) return printf("%s: protect failed: %d\n", cases[i].name, error), 1;
    for (int n = 0; n < 1000; n++) {
      int got = ((function)p)();
      if (got != (int)value) return printf("%s: got %d instead of %u\n", cases[i].name, got, value), 1;
    }
  }
  return 0;
}

int main(int argc, char **argv) {
  int failed = 0;
  setbuf(stdout, 0);
  for (int i = 0; i < CASES; i++) {
    if (argc > 1) {
      if (!strcmp(argv[1], cases[i].name)) return run(i);
      continue;
    }
    pid_t child = fork();
    if (!child) _exit(run(i));
    int status = 0;
    if (child < 0 || waitpid(child, &status, 0) != child) return perror("fork"), 1;
    printf("%s: %s (status %#x)\n", cases[i].name, status ? "FAIL" : "ok", status);
    failed |= status != 0;
  }
  return argc > 1 ? 2 : failed;
}

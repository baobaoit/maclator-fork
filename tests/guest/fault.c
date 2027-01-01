// Crashes in different ways: fault read|default|thread|raise|ignored
#include <pthread.h>
#include <signal.h>
#include <string.h>
#include <unistd.h>

static void *crash(void *unused) {
  (void)unused;
  *(volatile int *)0x10 = 1;
  return 0;
}

int main(int argc, char **argv) {
  const char *how = argc > 1 ? argv[1] : "read";
  if (!strcmp(how, "raise")) kill(getpid(), SIGSEGV), sleep(5);
  if (!strcmp(how, "ignored")) { // ignored first, then not any more
    signal(SIGSEGV, SIG_IGN);
    kill(getpid(), SIGSEGV);
    signal(SIGSEGV, SIG_DFL);
    kill(getpid(), SIGSEGV);
    sleep(5);
    return 0;
  }
  if (!strcmp(how, "default")) signal(SIGSEGV, SIG_DFL), signal(SIGBUS, SIG_DFL);
  if (!strcmp(how, "thread")) {
    pthread_t t;
    pthread_create(&t, 0, crash, 0);
    pthread_join(t, 0);
  }
  return *(volatile int *)0x10;
}

/* Moves the wall clock of one program by PAHREBA_CLOCK_SHIFT seconds (macOS, DYLD_INSERT_LIBRARIES).
   Monotonic clocks stay as they are, like after a correction by NTP or by hand. */
#include <stdlib.h>
#include <sys/time.h>
#include <time.h>

static long shift(void) { const char *s = getenv("PAHREBA_CLOCK_SHIFT"); return s ? atol(s) : 0; }

static int my_clock_gettime(clockid_t id, struct timespec *t) {
    int r = clock_gettime(id, t);
    if (r == 0 && id == CLOCK_REALTIME) t->tv_sec += shift();
    return r;
}
static int my_gettimeofday(struct timeval *t, void *z) {
    int r = gettimeofday(t, z);
    if (r == 0 && t) t->tv_sec += shift();
    return r;
}
__attribute__((used, section("__DATA,__interpose"))) static struct { const void *new_, *old; } swaps[] = {
    {(const void *)my_clock_gettime, (const void *)clock_gettime},
    {(const void *)my_gettimeofday, (const void *)gettimeofday},
};

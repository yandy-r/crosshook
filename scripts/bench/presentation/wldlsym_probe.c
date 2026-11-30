/*
 * wldlsym_probe.c - a probe library for wldlsym_selftest.c, built twice (PROBE_ID 'a' and 'b').
 *
 * BENCH TOOLING ONLY; built and run by `bench_shim.py --check`, never loaded into an app. Both
 * copies define wldlsym_probe_id. Copy 'a' (PROBE_FIRST) also asks dlsym for the RTLD_NEXT
 * definition, which must be copy 'b' (the next object after 'a'), not 'a' itself (the next
 * object after the shim): that only holds if the shim's dlsym keeps the caller's identity.
 */
#define _GNU_SOURCE
#include <dlfcn.h>

int wldlsym_probe_id(void) {
    return PROBE_ID;
}

#ifdef PROBE_FIRST
int wldlsym_probe_next(void) {
    int (*next)(void) = (int (*)(void))dlsym(RTLD_NEXT, "wldlsym_probe_id");
    return next ? next() : 0;
}
#endif

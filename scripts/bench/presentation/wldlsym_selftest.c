/*
 * wldlsym_selftest.c - checks wldlsym.c inside a process that LD_PRELOADs the built shim.
 *
 * BENCH TOOLING ONLY; built and run by `bench_shim.py --check`, never loaded into an app. Linked
 * against libwldlsym_probe_a.so then libwldlsym_probe_b.so. Exits non-zero on any failure.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

int wldlsym_probe_next(void);

static int g_failures;

#define CHECK(cond)                                                              \
    do {                                                                         \
        if (!(cond)) {                                                           \
            fprintf(stderr, "wldlsym_selftest: line %d: %s\n", __LINE__, #cond); \
            g_failures++;                                                        \
        }                                                                        \
    } while (0)

/* True when addr lies in the object whose file name contains `part`. */
static int defined_in(void *addr, const char *part) {
    Dl_info info;
    return addr && dladdr(addr, &info) && info.dli_fname && strstr(info.dli_fname, part);
}

static const char *const HOOKED[] = {"wl_proxy_add_dispatcher", "wl_proxy_add_listener",
                                     "wl_proxy_destroy", "wl_proxy_marshal_flags",
                                     "wl_proxy_marshal_array_flags", "wl_proxy_marshal_array",
                                     "wl_proxy_marshal_array_constructor_versioned"};

int main(void) {
    /* The test means nothing unless the shim's dlsym is the one this process calls. */
    CHECK(defined_in(dlsym(RTLD_DEFAULT, "dlsym"), "libwlpresent"));

    /* RTLD_NEXT from probe 'a' is probe 'b': the shim did not become the caller. */
    CHECK(wldlsym_probe_next() == 'b');

    /* A handle lookup of a hooked name (wayland-sys `dlopen`) gets the shim's hook. */
    void *wayland = dlopen("libwayland-client.so.0", RTLD_NOW | RTLD_LOCAL);
    CHECK(wayland != NULL);
    if (wayland) {
        for (size_t i = 0; i < sizeof HOOKED / sizeof HOOKED[0]; i++) {
            void *found = dlsym(wayland, HOOKED[i]);
            if (!defined_in(found, "libwlpresent"))
                fprintf(stderr, "wldlsym_selftest: %s not redirected to the shim\n", HOOKED[i]);
            CHECK(defined_in(found, "libwlpresent"));
            CHECK(found == dlsym(RTLD_DEFAULT, HOOKED[i]));
        }
        /* Names the shim does not hook keep libwayland's own definition. */
        CHECK(defined_in(dlsym(wayland, "wl_proxy_get_id"), "libwayland-client"));
        CHECK(dlsym(wayland, "wldlsym_no_such_symbol") == NULL);
        dlclose(wayland);
    }

    /* A handle to an object that does not define a hooked name still finds nothing. */
    void *probe = dlopen("libwldlsym_probe_b.so", RTLD_NOW | RTLD_NOLOAD);
    CHECK(probe != NULL);
    if (probe) {
        CHECK(dlsym(probe, "wl_proxy_destroy") == NULL);
        dlclose(probe);
    }

    /* A handle whose own object defines a hooked name keeps that definition, not the hook. */
    void *own = dlopen("libwldlsym_probe_c.so", RTLD_NOW | RTLD_LOCAL);
    CHECK(own != NULL);
    if (own) {
        void *found = dlsym(own, "wl_proxy_destroy");
        CHECK(defined_in(found, "libwldlsym_probe_c"));
        dlclose(own);
    }

    if (g_failures) {
        fprintf(stderr, "wldlsym_selftest: %d check(s) failed\n", g_failures);
        return 1;
    }
    puts("wldlsym_selftest: ok");
    return 0;
}

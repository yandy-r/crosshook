/*
 * wldlsym.c - make the shim's libwayland hooks reach clients that load libwayland with dlopen.
 *
 * BENCH TOOLING ONLY. wayland-sys built with its `dlopen` feature (wgpu-hal enables it, so every
 * gpui, iced or winit client gets it) opens libwayland-client itself and resolves each entry
 * point with dlsym(handle, name). A lookup through a handle searches only that object and its
 * dependencies, so the LD_PRELOADed hooks are skipped. This dlsym answers a handle lookup of a
 * hooked libwayland symbol with the shim's hook, exactly as a direct link would have bound it.
 *
 * Every other lookup must behave as if the shim were absent. glibc resolves RTLD_NEXT and
 * RTLD_DEFAULT relative to the object that called dlsym (its return address), so pass-through
 * calls are guaranteed tail calls (musttail: GCC 15+, clang), so the real dlsym sees the client's
 * return address, not the shim's. `bench_shim.py --check` runs wldlsym_selftest.c, which fails
 * if that ever stops being true.
 * dlvsym is not interposed: wayland-sys never uses it.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>
#include <wayland-client.h>

typedef void *(*dlsym_fn)(void *, const char *);

#if defined(__has_attribute)
#if __has_attribute(musttail)
#define WLP_MUSTTAIL __attribute__((musttail))
#endif
#endif
#ifndef WLP_MUSTTAIL
#error "the dlsym pass-through needs __attribute__((musttail)) (GCC 15+ or clang)"
#endif

/* The libwayland entry points the shim defines (wlpresent.c, wlfocus.c) and their hooks. */
static const struct {
    const char *name;
    void (*hook)(void);
} HOOKS[] = {
    {"wl_proxy_add_dispatcher", (void (*)(void))wl_proxy_add_dispatcher},
    {"wl_proxy_add_listener", (void (*)(void))wl_proxy_add_listener},
    {"wl_proxy_destroy", (void (*)(void))wl_proxy_destroy},
    {"wl_proxy_marshal_flags", (void (*)(void))wl_proxy_marshal_flags},
    {"wl_proxy_marshal_array_flags", (void (*)(void))wl_proxy_marshal_array_flags},
    {"wl_proxy_marshal_array", (void (*)(void))wl_proxy_marshal_array},
    {"wl_proxy_marshal_array_constructor_versioned",
     (void (*)(void))wl_proxy_marshal_array_constructor_versioned},
};

/* The shim's hook for a libwayland entry point, or NULL for a name the shim does not hook. */
static void *hook_for(const char *name) {
    for (size_t i = 0; i < sizeof HOOKS / sizeof HOOKS[0]; i++)
        if (strcmp(name, HOOKS[i].name) == 0) return (void *)HOOKS[i].hook;
    return NULL;
}

static dlsym_fn real_dlsym(void) {
    static dlsym_fn real;
    dlsym_fn fn = __atomic_load_n(&real, __ATOMIC_ACQUIRE);
    if (!fn) {
        fn = (dlsym_fn)dlvsym(RTLD_NEXT, "dlsym", "GLIBC_2.34");
        if (!fn) fn = (dlsym_fn)dlvsym(RTLD_NEXT, "dlsym", "GLIBC_2.2.5"); /* x86_64 base */
        if (!fn) fn = (dlsym_fn)dlvsym(RTLD_NEXT, "dlsym", "GLIBC_2.17");  /* aarch64 base */
        if (!fn) abort();
        __atomic_store_n(&real, fn, __ATOMIC_RELEASE);
    }
    return fn;
}

/* A handle lookup that found libwayland's own definition (the one RTLD_NEXT from the shim
 * finds) is answered with the hook; a handle to any other object keeps its own answer. A
 * handle lookup does not depend on the caller, so this path need not be a tail call. */
static void *redirect(dlsym_fn fn, void *handle, const char *name, void *hook) {
    void *found = fn(handle, name);
    return found && found == fn(RTLD_NEXT, name) ? hook : found;
}

void *dlsym(void *handle, const char *name) {
    dlsym_fn fn = real_dlsym();
    void *hook = (handle != RTLD_NEXT && handle != RTLD_DEFAULT) ? hook_for(name) : NULL;
    if (hook) return redirect(fn, handle, name, hook);
    WLP_MUSTTAIL return fn(handle, name);
}

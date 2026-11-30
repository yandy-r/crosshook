/*
 * wlfocus_dispatch.h - pure dispatcher-table helpers shared by wlfocus.c and wlfocus_selftest.c.
 *
 * BENCH TOOLING ONLY. wayland-rs clients (winit, gpui, iced) never call wl_proxy_add_listener:
 * they install one dispatcher per proxy with wl_proxy_add_dispatcher. The shim keeps one entry
 * per wrapped proxy (its original dispatcher and its class) in a fixed table. Nothing here
 * locks or touches shim state; the caller holds the table lock. Everything is static.
 */
#ifndef WLFOCUS_DISPATCH_H
#define WLFOCUS_DISPATCH_H

#include <string.h>
#include <wayland-client.h>

enum { DISP_NONE = 0, DISP_KB = 1, DISP_PTR = 2, DISP_TL = 3 };

struct disp_entry {
    const void *proxy; /* NULL: free slot */
    wl_dispatcher_func_t fn;
    int cls;
};

/* The class a proxy's dispatcher is wrapped for, or DISP_NONE. */
static inline int disp_class(const char *cls) {
    if (!cls) return DISP_NONE;
    if (strcmp(cls, "wl_keyboard") == 0) return DISP_KB;
    if (strcmp(cls, "wl_pointer") == 0) return DISP_PTR;
    if (strcmp(cls, "xdg_toplevel") == 0) return DISP_TL;
    return DISP_NONE;
}

/* Writes {proxy, fn, cls} into the proxy's existing entry (a stale one left by a destroy the
 * shim never saw, or a live one a duplicate add would keep) or else the first free slot, and
 * saves the slot's previous content in *saved so disp_restore can undo the claim. Returns the
 * slot index, or -1 when the table is full. */
static inline int disp_claim(struct disp_entry *table, int n, const void *proxy,
                             wl_dispatcher_func_t fn, int cls, struct disp_entry *saved) {
    int slot = -1;
    for (int i = 0; i < n; i++) {
        if (table[i].proxy == proxy) {
            slot = i;
            break;
        }
        if (slot < 0 && !table[i].proxy) slot = i;
    }
    if (slot < 0) return -1;
    *saved = table[slot];
    table[slot] = (struct disp_entry){proxy, fn, cls};
    return slot;
}

/* Undoes disp_claim after the real wl_proxy_add_dispatcher refused the proxy (it already had a
 * listener or dispatcher): a live entry gets its original dispatcher back, a free slot is freed. */
static inline void disp_restore(struct disp_entry *table, int slot, const struct disp_entry *saved) {
    table[slot] = *saved;
}

/* The entry for proxy, or NULL. */
static inline const struct disp_entry *disp_lookup(const struct disp_entry *table, int n,
                                                   const void *proxy) {
    for (int i = 0; i < n; i++)
        if (table[i].proxy == proxy) return &table[i];
    return NULL;
}

/* Frees the proxy's entry, if any; a reused address then starts from a free slot. */
static inline void disp_forget(struct disp_entry *table, int n, const void *proxy) {
    for (int i = 0; i < n; i++)
        if (table[i].proxy == proxy) memset(&table[i], 0, sizeof table[i]);
}

#endif

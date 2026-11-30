/*
 * wlfocus_selftest.c - checks the pure listener-slot helpers against libwayland's own
 * wl_pointer and wl_keyboard interface tables, and the dispatcher-table helpers used for
 * wayland-rs clients. BENCH TOOLING ONLY; built and run by
 * `bench_shim.py --check`, never loaded into an app. Exits non-zero on any failure.
 */
#include <stdio.h>
#include <string.h>
#include "wlfocus_dispatch.h"
#include "wlfocus_slots.h"

static int g_failures;

#define CHECK(cond)                                                              \
    do {                                                                         \
        if (!(cond)) {                                                           \
            fprintf(stderr, "wlfocus_selftest: line %d: %s\n", __LINE__, #cond); \
            g_failures++;                                                        \
        }                                                                        \
    } while (0)

static const struct wl_message *find_event(const struct wl_interface *iface, const char *name) {
    for (int i = 0; i < iface->event_count; i++)
        if (strcmp(iface->events[i].name, name) == 0) return &iface->events[i];
    return NULL;
}

static int event_index(const struct wl_interface *iface, const char *name) {
    const struct wl_message *event = find_event(iface, name);
    return event ? (int)(event - iface->events) : -1;
}

static void check_since(const struct wl_interface *iface, const char *name, uint32_t since) {
    const struct wl_message *event = find_event(iface, name);
    if (!event) {
        fprintf(stderr, "wlfocus_selftest: %s has no event %s\n", iface->name, name);
        g_failures++;
        return;
    }
    uint32_t got = event_since(event);
    if (got != since) {
        fprintf(stderr, "wlfocus_selftest: %s.%s since %u, expected %u\n", iface->name, name, got, since);
        g_failures++;
    }
}

static void test_signature_parsing(void) {
    struct wl_message m = {"synthetic", NULL, NULL};
    CHECK(event_since(&m) == 1); /* no signature */
    m.signature = "";
    CHECK(event_since(&m) == 1);
    m.signature = "uoo";
    CHECK(event_since(&m) == 1); /* no leading version */
    m.signature = "?o";
    CHECK(event_since(&m) == 1);
    m.signature = "5";
    CHECK(event_since(&m) == 5);
    m.signature = "8uu";
    CHECK(event_since(&m) == 8);
    m.signature = "10u";
    CHECK(event_since(&m) == 10); /* more than one digit */
    m.signature = "12?o";
    CHECK(event_since(&m) == 12);
}

static void test_event_versions(void) {
    check_since(&wl_pointer_interface, "enter", 1);
    check_since(&wl_pointer_interface, "leave", 1);
    check_since(&wl_pointer_interface, "frame", 5);
    check_since(&wl_pointer_interface, "axis_source", 5);
    check_since(&wl_pointer_interface, "axis_value120", 8);
    check_since(&wl_pointer_interface, "axis_relative_direction", 9);
    check_since(&wl_keyboard_interface, "keymap", 1);
    check_since(&wl_keyboard_interface, "enter", 1);
    check_since(&wl_keyboard_interface, "leave", 1);
    check_since(&wl_keyboard_interface, "repeat_info", 4);
}

/* The wrapped opcodes must name the events they claim to. */
static void test_wrapped_opcodes(void) {
    CHECK(event_index(&wl_keyboard_interface, "enter") == KB_ENTER);
    CHECK(event_index(&wl_keyboard_interface, "leave") == KB_LEAVE);
    CHECK(event_index(&wl_pointer_interface, "enter") == PTR_ENTER);
    CHECK(event_index(&wl_pointer_interface, "leave") == PTR_LEAVE);
}

static void test_slot_provided(void) {
    const struct wl_interface *ptr = &wl_pointer_interface, *kb = &wl_keyboard_interface;
    int frame = event_index(ptr, "frame"), v120 = event_index(ptr, "axis_value120");
    int repeat = event_index(kb, "repeat_info");
    CHECK(frame >= 0 && v120 >= 0 && repeat >= 0);

    CHECK(slot_provided(ptr, PTR_ENTER, 1));
    CHECK(slot_provided(ptr, PTR_LEAVE, 1));
    CHECK(!slot_provided(ptr, (unsigned)frame, 4));
    CHECK(slot_provided(ptr, (unsigned)frame, 5));
    CHECK(!slot_provided(ptr, (unsigned)v120, 7));
    CHECK(slot_provided(ptr, (unsigned)v120, 8));
    CHECK(slot_provided(ptr, (unsigned)v120, 9));
    CHECK(slot_provided(kb, KB_ENTER, 1));
    CHECK(!slot_provided(kb, (unsigned)repeat, 3));
    CHECK(slot_provided(kb, (unsigned)repeat, 4));

    /* Version 0 provides no slot at all: the shim must not read any of a table it cannot size. */
    for (int i = 0; i < ptr->event_count; i++) CHECK(!slot_provided(ptr, (unsigned)i, 0));
    for (int i = 0; i < kb->event_count; i++) CHECK(!slot_provided(kb, (unsigned)i, 0));

    /* At the interface's own version every event is delivered. */
    for (int i = 0; i < ptr->event_count; i++) CHECK(slot_provided(ptr, (unsigned)i, (uint32_t)ptr->version));
    for (int i = 0; i < kb->event_count; i++) CHECK(slot_provided(kb, (unsigned)i, (uint32_t)kb->version));
}

static int disp_a(const void *d, void *t, uint32_t o, const struct wl_message *m, union wl_argument *a) {
    (void)d, (void)t, (void)o, (void)m, (void)a;
    return 1;
}

static int disp_b(const void *d, void *t, uint32_t o, const struct wl_message *m, union wl_argument *a) {
    (void)d, (void)t, (void)o, (void)m, (void)a;
    return 2;
}

static void test_disp_class(void) {
    CHECK(disp_class("wl_keyboard") == DISP_KB);
    CHECK(disp_class("wl_pointer") == DISP_PTR);
    CHECK(disp_class("xdg_toplevel") == DISP_TL);
    CHECK(disp_class("wl_surface") == DISP_NONE);
    CHECK(disp_class("") == DISP_NONE);
    CHECK(disp_class(NULL) == DISP_NONE);
}

static void test_disp_table(void) {
    struct disp_entry table[2];
    memset(table, 0, sizeof table);
    int p1, p2, p3; /* only their addresses are used, as proxy keys */
    struct disp_entry saved;

    /* A new proxy takes the first free slot; the saved content is the free slot. */
    int s1 = disp_claim(table, 2, &p1, disp_a, DISP_KB, &saved);
    CHECK(s1 == 0 && saved.proxy == NULL);
    const struct disp_entry *e = disp_lookup(table, 2, &p1);
    CHECK(e && e->fn == disp_a && e->cls == DISP_KB);

    /* A refused add (libwayland already had a dispatcher) is undone: the slot is free again. */
    int s2 = disp_claim(table, 2, &p2, disp_b, DISP_PTR, &saved);
    CHECK(s2 == 1);
    disp_restore(table, s2, &saved);
    CHECK(disp_lookup(table, 2, &p2) == NULL);

    /* A second add for a live proxy claims its own entry and a refusal restores the original. */
    int s3 = disp_claim(table, 2, &p1, disp_b, DISP_PTR, &saved);
    CHECK(s3 == 0 && saved.fn == disp_a && saved.cls == DISP_KB);
    disp_restore(table, s3, &saved);
    e = disp_lookup(table, 2, &p1);
    CHECK(e && e->fn == disp_a && e->cls == DISP_KB);

    /* A reused address whose destroy the shim missed: the accepted add replaces the stale entry. */
    int s4 = disp_claim(table, 2, &p1, disp_b, DISP_TL, &saved);
    CHECK(s4 == 0);
    e = disp_lookup(table, 2, &p1);
    CHECK(e && e->fn == disp_b && e->cls == DISP_TL);

    /* Full table: no slot, nothing changed. */
    CHECK(disp_claim(table, 2, &p2, disp_a, DISP_KB, &saved) == 1);
    CHECK(disp_claim(table, 2, &p3, disp_a, DISP_KB, &saved) == -1);
    CHECK(disp_lookup(table, 2, &p3) == NULL);

    /* A forgotten proxy has no entry and its slot is reused. */
    disp_forget(table, 2, &p1);
    CHECK(disp_lookup(table, 2, &p1) == NULL);
    CHECK(disp_claim(table, 2, &p3, disp_a, DISP_PTR, &saved) == 0);
    disp_forget(table, 2, &p1); /* unknown proxy: no-op */
    CHECK(disp_lookup(table, 2, &p3) != NULL && disp_lookup(table, 2, &p2) != NULL);
}

int main(void) {
    test_signature_parsing();
    test_event_versions();
    test_wrapped_opcodes();
    test_slot_provided();
    test_disp_class();
    test_disp_table();
    if (g_failures) {
        fprintf(stderr, "wlfocus_selftest: %d check(s) failed\n", g_failures);
        return 1;
    }
    puts("wlfocus_selftest: ok");
    return 0;
}

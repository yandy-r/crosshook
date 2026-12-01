//! Desktop metadata for the Classic shell.

use crosshook_app::instance_lock::APP_ID;
use gtk::prelude::ObjectExt;

/// Call after Tauri initializes GTK and before it creates the first window.
pub(crate) fn apply() {
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };

    if display.type_().name() == "GdkWaylandDisplay" {
        // GTK 3 uses the GLib program name for xdg_toplevel.app_id. The
        // instance lock remains the owner of the D-Bus application name.
        gtk::glib::set_prgname(Some(APP_ID));
    } else {
        // Match the Classic desktop entry's StartupWMClass on X11.
        gtk::gdk::set_program_class("CrossHook");
    }
}

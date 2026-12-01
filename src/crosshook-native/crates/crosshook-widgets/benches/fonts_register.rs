//! Headless cost of registering the embedded faces with gpui's real Linux text system.
//!
//! Run with `cargo bench -p crosshook-widgets --bench fonts_register`. The thread-local text
//! system persists between iterations, so Criterion reports repeated registration; use the
//! ignored `font_register_cost` integration test for the one-shot startup and RSS delta.

use crosshook_widgets::theme::fonts;
use gpui::BenchAppContext;

#[gpui::bench]
fn fonts_register(cx: &mut BenchAppContext) {
    cx.bench_iter(|cx| {
        cx.update(|cx| fonts::register(cx).expect("embedded fonts register"));
    });
}

gpui::bench_group!(benches, fonts_register);
gpui::bench_main!(benches);

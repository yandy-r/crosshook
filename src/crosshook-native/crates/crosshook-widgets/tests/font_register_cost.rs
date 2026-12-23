//! Manual, one-shot startup/RSS probe for the embedded fonts on Linux.
//!
//! Unlike a default `TestAppContext`, this injects gpui's real headless Linux text system. Run
//! alone with `--ignored --exact font_register_cost --nocapture --test-threads=1`; the timing and
//! page-granular RSS values are observations, not timing-sensitive test assertions.

#![cfg(target_os = "linux")]

use std::{fs, time::Instant};

use crosshook_widgets::theme::fonts;
use gpui::{TestAppContext, TestDispatcher};

#[derive(Clone, Copy)]
struct RssSample {
    vm_kib: u64,
    smaps_kib: u64,
}

fn rss_now() -> RssSample {
    RssSample {
        vm_kib: proc_field_kib("/proc/self/status", "VmRSS:"),
        smaps_kib: proc_field_kib("/proc/self/smaps_rollup", "Rss:"),
    }
}

fn proc_field_kib(path: &str, field: &str) -> u64 {
    let contents = fs::read_to_string(path).expect("read proc field");
    let line = contents
        .lines()
        .find(|line| line.starts_with(field))
        .unwrap_or_else(|| panic!("{field} missing from {path}"));
    let mut parts = line[field.len()..].split_whitespace();
    let value = parts
        .next()
        .expect("proc value")
        .parse()
        .expect("numeric KiB");
    assert_eq!(parts.next(), Some("kB"), "{field} unit in {path}");
    value
}

#[test]
#[ignore = "manual benchmark; run alone and record the observations"]
fn font_register_cost() {
    let cx = TestAppContext::build_with_text_system(
        TestDispatcher::new(0),
        Some("font_register_cost"),
        gpui_platform::current_platform(true).text_system(),
    );
    let before = rss_now();

    let started = Instant::now();
    cx.update(|cx| fonts::register(cx).expect("embedded fonts register"));
    let elapsed = started.elapsed();

    let after = rss_now();
    println!(
        "fonts::register one-shot: elapsed={elapsed:?}; VmRSS {} -> {} KiB; smaps RSS {} -> {} KiB",
        before.vm_kib, after.vm_kib, before.smaps_kib, after.smaps_kib
    );
}

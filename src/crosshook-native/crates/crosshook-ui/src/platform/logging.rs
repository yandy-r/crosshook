//! Forwards gpui's `log` records into CrossHook's `tracing` subscriber,
//! remembers the GPU adapter gpui selected and counts GPU device recoveries
//! (each one empties gpui's sprite atlas).
//!
//! `crosshook-app` installs a `tracing` subscriber during `App::bootstrap`;
//! gpui, wgpu and GPUI Kit log through the `log` facade, which nothing else
//! captures. Warnings and errors from every crate are forwarded; info lines
//! only from gpui's renderer modules, which carry the adapter selection.
//!
//! The gamepad stack is the one exception (YAN-839): gilrs and `gilrs_core`
//! never reach the log. Their lines carry device UUIDs and paths, mapping
//! text (which `SDL_GAMECONTROLLERCONFIG` can fill with user text) and raw
//! errors, and the bridge reader already reports availability in fixed
//! CrossHook-owned text. The filter sits in [`LogBridge::enabled`], so a gilrs
//! record is dropped before its arguments are ever formatted.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use crosshook_widgets::text::one_line;

/// gpui's adapter-selection line, e.g. `Selected GPU adapter: "…" (Vulkan)`.
const ADAPTER_PREFIX: &str = "Selected GPU adapter:";

/// gpui's line after it rebuilt a lost GPU device and emptied its atlas
/// (`gpui_wgpu::wgpu_renderer`, gpui-pre 0.3.14).
const GPU_RECOVERED: &str = "GPU recovery complete";

/// Longest forwarded message; third-party text is flattened to one line.
const MESSAGE_MAX: usize = 1000;

static SELECTED_ADAPTER: Mutex<Option<String>> = Mutex::new(None);
static GPU_RECOVERIES: AtomicU64 = AtomicU64::new(0);

struct LogBridge;

impl log::Log for LogBridge {
    fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
        !is_gamepad_target(meta.target())
            && (meta.level() <= log::Level::Warn
                || (meta.level() <= log::Level::Info && is_renderer_target(meta.target())))
    }

    fn log(&self, record: &log::Record<'_>) {
        // The gate comes before any formatting, and a direct call is held to it too.
        if !self.enabled(record.metadata()) {
            return;
        }
        let message = one_line(&record.args().to_string(), MESSAGE_MAX);
        if let Some(adapter) = message.strip_prefix(ADAPTER_PREFIX) {
            *SELECTED_ADAPTER
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(adapter.trim().to_owned());
        } else if message == GPU_RECOVERED {
            GPU_RECOVERIES.fetch_add(1, Ordering::Relaxed);
        }
        let target = record.target();
        match record.level() {
            log::Level::Error => tracing::error!(target: "gpui", source = target, "{message}"),
            log::Level::Warn => tracing::warn!(target: "gpui", source = target, "{message}"),
            _ => tracing::info!(target: "gpui", source = target, "{message}"),
        }
    }

    fn flush(&self) {}
}

fn is_renderer_target(target: &str) -> bool {
    target.starts_with("gpui_wgpu")
        || target.starts_with("gpui_linux")
        || target.starts_with("wgpu_hal")
}

/// Any target beginning with `gilrs`: the crate (`gilrs::…`) and its platform layer
/// (`gilrs_core::…`). Neither sets an explicit `target`, so the module path is what the
/// `log` facade reports.
fn is_gamepad_target(target: &str) -> bool {
    target.starts_with("gilrs")
}

/// Installs the bridge (once; later calls are no-ops). Call after the
/// `tracing` subscriber exists and before gpui starts.
pub fn install() {
    match log::set_logger(&LogBridge) {
        Ok(()) => log::set_max_level(log::LevelFilter::Info),
        Err(_) => tracing::warn!(
            "another log handler is installed; gpui diagnostics and the adapter name are not captured"
        ),
    }
}

/// The adapter gpui reported selecting, e.g. `"AMD Radeon RX 9070 XT" (Vulkan)`.
pub fn selected_adapter() -> Option<String> {
    SELECTED_ADAPTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// How many times gpui has recovered a lost GPU device in this process. Each
/// recovery empties the sprite atlas, so textures that keep no CPU-side
/// pixels (released covers) must be reloaded.
pub fn gpu_recoveries() -> u64 {
    GPU_RECOVERIES.load(Ordering::Relaxed)
}

/// `adapter="…" backend=… software=… driver="…"` for the window's GPU.
pub fn describe_adapter(specs: Option<gpui::GpuSpecs>) -> String {
    let selected = selected_adapter().unwrap_or_default();
    let backend = selected
        .rsplit_once('(')
        .map_or("unknown", |(_, backend)| backend.trim_end_matches(')'));
    match specs {
        Some(specs) => format!(
            "adapter={:?} backend={backend} software={} driver={:?}",
            specs.device_name, specs.is_software_emulated, specs.driver_name
        ),
        None => format!("adapter=unknown backend={backend}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Log as _;
    use std::sync::MutexGuard;

    const LEVELS: [log::Level; 5] = [
        log::Level::Error,
        log::Level::Warn,
        log::Level::Info,
        log::Level::Debug,
        log::Level::Trace,
    ];

    /// gilrs's module paths, as the `log` facade reports them (no explicit targets).
    const GAMEPAD_TARGETS: [&str; 5] = [
        "gilrs",
        "gilrs::gamepad",
        "gilrs::mapping",
        "gilrs_core",
        "gilrs_core::platform::linux::udev::gamepad",
    ];

    /// `SELECTED_ADAPTER` is global: the tests that touch it take turns.
    static ADAPTER_TURN: Mutex<()> = Mutex::new(());

    fn adapter_turn() -> MutexGuard<'static, ()> {
        ADAPTER_TURN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn reset_adapter() {
        *SELECTED_ADAPTER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    fn metadata(level: log::Level, target: &str) -> log::Metadata<'_> {
        log::Metadata::builder().level(level).target(target).build()
    }

    fn record<'a>(
        level: log::Level,
        target: &'a str,
        args: std::fmt::Arguments<'a>,
    ) -> log::Record<'a> {
        log::Record::builder()
            .level(level)
            .target(target)
            .args(args)
            .build()
    }

    #[test]
    fn captures_the_adapter_line_and_filters_noise() {
        let _turn = adapter_turn();
        reset_adapter();
        let bridge = LogBridge;
        assert!(bridge.enabled(&metadata(log::Level::Info, "gpui_wgpu::wgpu_context")));
        assert!(!bridge.enabled(&metadata(log::Level::Info, "naga::front")));
        bridge.log(&record(
            log::Level::Info,
            "gpui_wgpu::wgpu_context",
            format_args!("Selected GPU adapter: \"Test GPU\" (Vulkan)"),
        ));
        assert_eq!(selected_adapter().as_deref(), Some("\"Test GPU\" (Vulkan)"));
    }

    #[test]
    fn counts_gpu_recoveries() {
        let bridge = LogBridge;
        let before = gpu_recoveries();
        bridge.log(&record(
            log::Level::Info,
            "gpui_wgpu::wgpu_renderer",
            format_args!("{GPU_RECOVERED}"),
        ));
        assert!(gpu_recoveries() > before);
        let after = gpu_recoveries();
        bridge.log(&record(
            log::Level::Info,
            "naga::front",
            format_args!("{GPU_RECOVERED}"),
        ));
        assert_eq!(gpu_recoveries(), after, "only gpui's renderer counts");
    }

    #[test]
    fn gilrs_targets_are_disabled_at_every_level() {
        let bridge = LogBridge;
        for level in LEVELS {
            for target in GAMEPAD_TARGETS {
                assert!(
                    !bridge.enabled(&metadata(level, target)),
                    "{level} {target}"
                );
            }
        }
    }

    #[test]
    fn other_targets_keep_their_levels() {
        let bridge = LogBridge;
        // Warnings and errors from every other crate.
        for target in ["naga::front", "gpui", "wgpu_core::device"] {
            assert!(
                bridge.enabled(&metadata(log::Level::Warn, target)),
                "{target}"
            );
            assert!(
                bridge.enabled(&metadata(log::Level::Error, target)),
                "{target}"
            );
        }
        // Info only from the renderer modules; debug and trace from nothing.
        for target in [
            "gpui_wgpu::wgpu_context",
            "gpui_linux::x11",
            "wgpu_hal::vulkan",
        ] {
            assert!(
                bridge.enabled(&metadata(log::Level::Info, target)),
                "{target}"
            );
            assert!(
                !bridge.enabled(&metadata(log::Level::Debug, target)),
                "{target}"
            );
            assert!(
                !bridge.enabled(&metadata(log::Level::Trace, target)),
                "{target}"
            );
        }
        assert!(!bridge.enabled(&metadata(log::Level::Info, "naga::front")));
    }

    #[test]
    fn direct_log_calls_from_gilrs_forward_nothing() {
        let _turn = adapter_turn();
        reset_adapter();
        let bridge = LogBridge;
        for level in LEVELS {
            for target in ["gilrs", "gilrs_core"] {
                // Adapter-shaped text: were the record processed, the bridge would remember it.
                bridge.log(&record(
                    level,
                    target,
                    format_args!("{ADAPTER_PREFIX} \"{target}\" (Vulkan)"),
                ));
            }
        }
        assert_eq!(selected_adapter(), None);
    }
}

//! Forwards gpui's `log` records into CrossHook's `tracing` subscriber,
//! remembers the GPU adapter gpui selected and counts the times gpui emptied
//! its sprite atlas (a GPU device recovery, or repeated frame errors).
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

/// gpui's adapter enumeration: this header, then one `- <name> (vendor=…,
/// device=…, backend=…, type=…)` line per adapter (leading spaces collapse in
/// `one_line`).
const ADAPTERS_HEADER_PREFIX: &str = "Found ";
const ADAPTERS_HEADER_SUFFIX: &str = "GPU adapter(s):";
/// Most adapters remembered.
const ADAPTERS_MAX: usize = 16;

/// gpui's frame-error line, `GPU error during frame (failure N of 10): …`.
/// At the sixth consecutive failure it empties the atlas (same module).
const FRAME_ERROR_PREFIX: &str = "GPU error during frame (failure ";
const ATLAS_CLEARING_FAILURE: u32 = 6;

/// Longest forwarded message; third-party text is flattened to one line.
const MESSAGE_MAX: usize = 1000;

static SELECTED_ADAPTER: Mutex<Option<String>> = Mutex::new(None);
static ADAPTERS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ATLAS_RESETS: AtomicU64 = AtomicU64::new(0);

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
        } else if message.starts_with(ADAPTERS_HEADER_PREFIX)
            && message.ends_with(ADAPTERS_HEADER_SUFFIX)
        {
            // A new enumeration (a window, or a GPU device recovery).
            lock(&ADAPTERS).clear();
        } else if let Some(adapter) = enumerated_adapter(&message) {
            let mut adapters = lock(&ADAPTERS);
            if adapters.len() < ADAPTERS_MAX {
                adapters.push(adapter.to_owned());
            }
        } else if empties_atlas(&message) {
            ATLAS_RESETS.fetch_add(1, Ordering::Relaxed);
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

/// The adapter of one gpui enumeration line, e.g.
/// `AMD Radeon RX 9070 XT (RADV GFX1201) (vendor=0x1002, device=0x7550, backend=Vulkan, type=DiscreteGpu)`.
fn enumerated_adapter(message: &str) -> Option<&str> {
    message
        .strip_prefix("- ")
        .filter(|rest| rest.contains("backend=") && rest.ends_with(')') && rest.contains("type="))
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether gpui logged that it emptied its sprite atlas.
fn empties_atlas(message: &str) -> bool {
    message == GPU_RECOVERED
        || message
            .strip_prefix(FRAME_ERROR_PREFIX)
            .and_then(|rest| rest.split_once(' '))
            .and_then(|(failure, _)| failure.parse::<u32>().ok())
            == Some(ATLAS_CLEARING_FAILURE)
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

/// The adapters gpui enumerated for its last window, in its preference order
/// (M5-03 diagnostics). Empty before any window.
pub fn enumerated_adapters() -> Vec<String> {
    lock(&ADAPTERS).clone()
}

/// How many times gpui has emptied its sprite atlas in this process (a GPU
/// device recovery, or six consecutive frame errors). Textures that keep no
/// CPU-side pixels (released covers) must then be reloaded.
pub fn atlas_resets() -> u64 {
    ATLAS_RESETS.load(Ordering::Relaxed)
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
    fn captures_gpuis_adapter_enumeration_and_restarts_it() {
        let _turn = adapter_turn();
        let bridge = LogBridge;
        let log = |message: std::fmt::Arguments<'_>| {
            bridge.log(&record(
                log::Level::Info,
                "gpui_wgpu::wgpu_context",
                message,
            ));
        };
        log(format_args!("Found 2 GPU adapter(s):"));
        log(format_args!(
            "  - AMD Radeon (RADV) (vendor=0x1002, device=0x7550, backend=Vulkan, type=DiscreteGpu)"
        ));
        log(format_args!(
            "  - llvmpipe (LLVM 21) (vendor=0x10005, device=0x0000, backend=Vulkan, type=Cpu)"
        ));
        log(format_args!(
            "Testing adapter: AMD Radeon (RADV) (Vulkan)..."
        ));
        assert_eq!(
            enumerated_adapters(),
            [
                "AMD Radeon (RADV) (vendor=0x1002, device=0x7550, backend=Vulkan, type=DiscreteGpu)",
                "llvmpipe (LLVM 21) (vendor=0x10005, device=0x0000, backend=Vulkan, type=Cpu)",
            ]
        );
        log(format_args!("Found 0 GPU adapter(s):"));
        assert!(enumerated_adapters().is_empty());
    }

    #[test]
    fn recognises_gpuis_atlas_resets() {
        assert!(empties_atlas("GPU recovery complete"));
        assert!(empties_atlas(
            "GPU error during frame (failure 6 of 10): Validation Error"
        ));
        assert!(!empties_atlas(
            "GPU error during frame (failure 5 of 10): Validation Error"
        ));
        assert!(!empties_atlas("GPU error during frame (failure x of 10)"));
        assert!(!empties_atlas(
            "Selected GPU adapter: \"Test GPU\" (Vulkan)"
        ));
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

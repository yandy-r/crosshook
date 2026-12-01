//! Forwards gpui's `log` records into CrossHook's `tracing` subscriber and
//! remembers the GPU adapter gpui selected.
//!
//! `crosshook-app` installs a `tracing` subscriber during `App::bootstrap`;
//! gpui, wgpu and GPUI Kit log through the `log` facade, which nothing else
//! captures. Warnings and errors from every crate are forwarded; info lines
//! only from gpui's renderer modules, which carry the adapter selection.

use std::sync::Mutex;

use crosshook_widgets::text::one_line;

/// gpui's adapter-selection line, e.g. `Selected GPU adapter: "…" (Vulkan)`.
const ADAPTER_PREFIX: &str = "Selected GPU adapter:";

/// Longest forwarded message; third-party text is flattened to one line.
const MESSAGE_MAX: usize = 1000;

static SELECTED_ADAPTER: Mutex<Option<String>> = Mutex::new(None);

struct LogBridge;

impl log::Log for LogBridge {
    fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
        meta.level() <= log::Level::Warn
            || (meta.level() <= log::Level::Info && is_renderer_target(meta.target()))
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let message = one_line(&record.args().to_string(), MESSAGE_MAX);
        if let Some(adapter) = message.strip_prefix(ADAPTER_PREFIX) {
            *SELECTED_ADAPTER
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(adapter.trim().to_owned());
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

    #[test]
    fn captures_the_adapter_line_and_filters_noise() {
        let bridge = LogBridge;
        let info = |target| {
            log::Metadata::builder()
                .level(log::Level::Info)
                .target(target)
                .build()
        };
        assert!(bridge.enabled(&info("gpui_wgpu::wgpu_context")));
        assert!(!bridge.enabled(&info("naga::front")));
        bridge.log(
            &log::Record::builder()
                .level(log::Level::Info)
                .target("gpui_wgpu::wgpu_context")
                .args(format_args!("Selected GPU adapter: \"Test GPU\" (Vulkan)"))
                .build(),
        );
        assert_eq!(selected_adapter().as_deref(), Some("\"Test GPU\" (Vulkan)"));
    }
}

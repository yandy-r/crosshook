//! Exports the ts-rs DTOs. Usage: `ts_rs_export [EXPORT_BASE]`; types land in
//! `EXPORT_BASE/generated/` (default: the checked-in `src/types`). Prefer
//! `scripts/gen-ts-types.sh`, which also formats the output.

#[cfg(feature = "ts-rs")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(crosshook_core::ts_rs_exports::default_export_base);
    crosshook_core::ts_rs_exports::export_ts_types(&base)
}

#[cfg(not(feature = "ts-rs"))]
fn main() {
    eprintln!("Enable the `ts-rs` feature to run this exporter (cargo run -p crosshook-core --features ts-rs --bin ts_rs_export)");
    std::process::exit(1);
}

#![cfg(feature = "ts-rs")]

use std::path::{Path, PathBuf};

use ts_rs::{Config, TS};

use crate::{
    onboarding::{
        Capability, CapabilityState, HostDistroFamily, HostToolCheckResult, HostToolDetails,
        HostToolInstallCommand, ReadinessCheckResult, SteamDeckCaveats, TrainerGuidanceContent,
        TrainerGuidanceEntry, UmuInstallGuidance,
    },
    profile::health::{
        HealthCheckSummary, HealthIssue, HealthIssueSeverity, HealthStatus, ProfileHealthReport,
    },
};

const GENERATED_BASE: &str = "../../src/types";

/// The checked-in export base (`src/crosshook-native/src/types`); types land in
/// its `generated/` directory through their `export_to` paths.
pub fn default_export_base() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(GENERATED_BASE)
}

/// Export a small set of representative arg/return DTOs to TypeScript via ts-rs,
/// into `base/generated/`. Gated behind the `ts-rs` feature.
///
/// ts-rs merges into existing files, so a type removed from Rust stays in a
/// reused output file; `scripts/gen-ts-types.sh` exports into a fresh directory.
pub fn export_ts_types(base: &Path) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(base.join("generated"))?;
    // Built explicitly rather than from `TS_RS_*` environment variables so the
    // output does not depend on the caller's environment.
    let cfg = Config::new().with_out_dir(base);

    export_onboarding(&cfg)?;
    export_health(&cfg)?;
    export_launch_hooks(&cfg)?;
    Ok(())
}

fn export_onboarding(cfg: &Config) -> Result<(), Box<dyn std::error::Error>> {
    HostDistroFamily::export(cfg)?;
    HostToolInstallCommand::export(cfg)?;
    HostToolCheckResult::export(cfg)?;
    UmuInstallGuidance::export(cfg)?;
    SteamDeckCaveats::export(cfg)?;
    HostToolDetails::export(cfg)?;
    CapabilityState::export(cfg)?;
    Capability::export(cfg)?;
    ReadinessCheckResult::export(cfg)?;
    TrainerGuidanceEntry::export(cfg)?;
    TrainerGuidanceContent::export(cfg)?;
    Ok(())
}

fn export_health(cfg: &Config) -> Result<(), Box<dyn std::error::Error>> {
    HealthStatus::export(cfg)?;
    HealthIssueSeverity::export(cfg)?;
    HealthIssue::export(cfg)?;
    ProfileHealthReport::export(cfg)?;
    HealthCheckSummary::export(cfg)?;
    Ok(())
}

fn export_launch_hooks(cfg: &Config) -> Result<(), Box<dyn std::error::Error>> {
    use crate::profile::{HookStage, LaunchHook};
    HookStage::export(cfg)?; // dependency first (LaunchHook references it)
    LaunchHook::export(cfg)?;
    Ok(())
}

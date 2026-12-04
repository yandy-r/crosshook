//! GPU facts read from inside the process's own view of the filesystem.
//!
//! [`has_nvidia_gpu`] answers from the DRM sysfs class; [`GpuEnvironment`]
//! (M5-03) adds the NVIDIA host driver version, the Flatpak GL extensions,
//! the Vulkan driver manifests and the adapter environment overrides that the
//! native UI's renderer decision and the diagnostics export read.
//!
//! Every probe here is a few small read-only file reads. Nothing spawns a
//! process, so the module stays outside the host-tool gateway (ADR-0001), and
//! it answers the same way inside the Flatpak sandbox, where `/proc`, `/sys`
//! and the GL extension mounts are visible read-only.

mod probe;
mod vendor;

pub use probe::{GpuEnvironment, GpuEnvironmentIssue, GpuProbeRoots, GPU_ENV_OVERRIDES};
pub use vendor::has_nvidia_gpu;

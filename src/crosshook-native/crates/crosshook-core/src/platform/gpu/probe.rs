//! The GPU environment probe (M5-03): what the renderer decision and the
//! diagnostics export need to know about the graphics stack, from file reads
//! only.
//!
//! * the NVIDIA host kernel driver version (`/proc/driver/nvidia/version`);
//! * inside Flatpak, the mounted `org.freedesktop.Platform.GL.*` extensions
//!   (`/usr/lib/<arch>-linux-gnu/GL/<name>`) and whether one matches that
//!   version: Flatpak's NVIDIA Vulkan and GL drivers come only from the
//!   `nvidia-<version>` extension, which must match the kernel driver exactly;
//! * the Vulkan driver manifests (`vulkan/icd.d/*.json`) the loader can see;
//! * the adapter and loader environment variables the user exported.
//!
//! [`GpuEnvironment::probe_with`] takes every root and the environment as
//! input, so tests run against temporary fixture trees.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::vendor::{pci_vendors_in, DRM_CLASS_ROOT, NVIDIA_VENDOR_ID};

/// Environment variables that steer the adapter or the graphics loaders,
/// reported when set. gpui honours the loader ones and `ZED_DEVICE_ID`;
/// `WGPU_*` and `ICED_*` are listed because users carry them over from other
/// wgpu apps, and gpui ignores them.
pub const GPU_ENV_OVERRIDES: [&str; 14] = [
    "CROSSHOOK_RENDERER",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "__EGL_VENDOR_LIBRARY_FILENAMES",
    "LIBGL_ALWAYS_SOFTWARE",
    "ZED_DEVICE_ID",
    "DRI_PRIME",
    "MESA_VK_DEVICE_SELECT",
    "__NV_PRIME_RENDER_OFFLOAD",
    "__GLX_VENDOR_LIBRARY_NAME",
    "WGPU_ADAPTER_NAME",
    "WGPU_BACKEND",
    "ICED_BACKEND",
    "ICED_PRESENT_MODE",
];

const NVIDIA_VERSION_PATH: &str = "/proc/driver/nvidia/version";
const DEFAULT_DATA_DIRS: &str = "/usr/local/share:/usr/share";
const ICD_SUBDIR: &str = "vulkan/icd.d";
/// Subdirectories of the Flatpak GL extension point that are merged views of
/// the mounted extensions, not extensions themselves.
const GL_MERGED_DIRS: [&str; 9] = [
    "OpenCL", "dri", "egl", "gbm", "glvnd", "lib", "share", "vdpau", "vulkan",
];
/// Longest environment value kept; longer ones are cut.
const ENV_VALUE_MAX: usize = 200;
/// Longest NVIDIA version string accepted.
const NVIDIA_VERSION_MAX: usize = 32;
/// Most directory entries read from one directory.
const DIR_ENTRIES_MAX: usize = 256;

/// Where the probe reads from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuProbeRoots {
    /// The NVIDIA kernel module's version file.
    pub nvidia_version: PathBuf,
    /// The Flatpak GL extension point (`/usr/lib/<arch>-linux-gnu/GL`).
    pub gl_extensions: PathBuf,
    /// The DRM sysfs class.
    pub drm_class: PathBuf,
    /// Vulkan driver manifest directories, in loader search order.
    pub vulkan_icd_dirs: Vec<PathBuf>,
}

impl GpuProbeRoots {
    /// The real locations, with the Vulkan search path derived from
    /// `xdg_data_dirs` (`$XDG_DATA_DIRS`, or its default when unset or empty)
    /// plus `/etc/xdg` and `/etc`.
    pub fn system(xdg_data_dirs: Option<&str>) -> Self {
        let data_dirs = xdg_data_dirs
            .filter(|dirs| !dirs.trim().is_empty())
            .unwrap_or(DEFAULT_DATA_DIRS);
        let mut vulkan_icd_dirs: Vec<PathBuf> = ["/etc/xdg", "/etc"]
            .into_iter()
            .chain(data_dirs.split(':'))
            .filter(|dir| dir.starts_with('/'))
            .map(|dir| Path::new(dir).join(ICD_SUBDIR))
            .collect();
        dedup_keep_order(&mut vulkan_icd_dirs);
        Self {
            nvidia_version: PathBuf::from(NVIDIA_VERSION_PATH),
            gl_extensions: PathBuf::from(format!(
                "/usr/lib/{}-linux-gnu/GL",
                std::env::consts::ARCH
            )),
            drm_class: PathBuf::from(DRM_CLASS_ROOT),
            vulkan_icd_dirs,
        }
    }
}

/// A graphics stack problem the probe can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuEnvironmentIssue {
    /// Flatpak with an NVIDIA kernel driver but no `GL.nvidia-*` extension
    /// mounted: neither NVIDIA Vulkan nor NVIDIA GL exists in the sandbox.
    NvidiaGlExtensionMissing {
        /// The host kernel driver version, e.g. `615.78.08`.
        host_version: String,
    },
    /// Flatpak with `GL.nvidia-*` extensions mounted, none of them for the
    /// host kernel driver's version.
    NvidiaGlExtensionMismatch {
        /// The host kernel driver version.
        host_version: String,
        /// The mounted NVIDIA extension names, e.g. `nvidia-610-10-01`.
        found: Vec<String>,
    },
}

impl GpuEnvironmentIssue {
    /// The Flathub extension that would fix the issue, e.g.
    /// `org.freedesktop.Platform.GL.nvidia-615-78-08`.
    pub fn wanted_extension(&self) -> String {
        let (Self::NvidiaGlExtensionMissing { host_version }
        | Self::NvidiaGlExtensionMismatch { host_version, .. }) = self;
        format!(
            "org.freedesktop.Platform.GL.{}",
            nvidia_extension_name(host_version)
        )
    }

    /// One line for logs and the diagnostics export.
    pub fn describe(&self) -> String {
        match self {
            Self::NvidiaGlExtensionMissing { host_version } => format!(
                "the Flatpak NVIDIA GL extension for driver {host_version} is not installed"
            ),
            Self::NvidiaGlExtensionMismatch {
                host_version,
                found,
            } => format!(
                "the Flatpak NVIDIA GL extension ({}) does not match driver {host_version}",
                found.join(", ")
            ),
        }
    }
}

/// What the probe found. Runtime-only: never persisted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GpuEnvironment {
    /// Running inside the Flatpak sandbox.
    pub flatpak: bool,
    /// Distinct PCI vendor ids of the DRM devices (`0x10de` is NVIDIA).
    pub pci_vendors: Vec<String>,
    /// The NVIDIA kernel driver version, when the module is loaded.
    pub nvidia_host_version: Option<String>,
    /// Mounted Flatpak GL extensions (`default`, `nvidia-615-78-08`, …);
    /// empty outside Flatpak.
    pub gl_extensions: Vec<String>,
    /// Vulkan driver manifest file names the loader can see, sorted.
    pub vulkan_icds: Vec<String>,
    /// Every [`GPU_ENV_OVERRIDES`] variable that is set, as `(key, value)`.
    pub env_overrides: Vec<(String, String)>,
    /// Problems found.
    pub issues: Vec<GpuEnvironmentIssue>,
}

impl GpuEnvironment {
    /// Probes the real system with the user's environment: a variable the
    /// native UI changed on this process reads as the user's own value
    /// (`inherited_env::user_var_os`). Non-UTF-8 values are read lossily.
    pub fn probe() -> Self {
        let read = |key: &str| {
            super::super::inherited_env::user_var_os(key)
                .map(|value| value.to_string_lossy().into_owned())
        };
        let data_dirs = read("XDG_DATA_DIRS");
        Self::probe_with(
            &GpuProbeRoots::system(data_dirs.as_deref()),
            super::super::is_flatpak(),
            read,
        )
    }

    /// Probes `roots`; `env` reads one environment variable.
    pub fn probe_with(
        roots: &GpuProbeRoots,
        flatpak: bool,
        env: impl Fn(&str) -> Option<String>,
    ) -> Self {
        let nvidia_host_version = read_small(&roots.nvidia_version)
            .as_deref()
            .and_then(parse_nvidia_version);
        let gl_extensions = if flatpak {
            gl_extensions_in(&roots.gl_extensions)
        } else {
            Vec::new()
        };
        let issues = match (flatpak, &nvidia_host_version) {
            (true, Some(version)) => nvidia_extension_issue(version, &gl_extensions)
                .into_iter()
                .collect(),
            _ => Vec::new(),
        };
        Self {
            flatpak,
            pci_vendors: pci_vendors_in(&roots.drm_class),
            nvidia_host_version,
            gl_extensions,
            vulkan_icds: vulkan_icds_in(&roots.vulkan_icd_dirs),
            env_overrides: GPU_ENV_OVERRIDES
                .iter()
                .filter_map(|key| env(key).map(|value| ((*key).to_owned(), bounded(&value))))
                .collect(),
            issues,
        }
    }

    /// The NVIDIA GL extension problem, if any.
    pub fn nvidia_issue(&self) -> Option<&GpuEnvironmentIssue> {
        self.issues.first()
    }

    /// Whether a GPU from a vendor other than NVIDIA is present (an AMD or
    /// Intel GPU, alone or next to an NVIDIA one).
    pub fn has_non_nvidia_gpu(&self) -> bool {
        self.pci_vendors.iter().any(|v| v != NVIDIA_VENDOR_ID)
    }

    /// A short multi-line report for logs and the diagnostics export.
    pub fn report(&self) -> String {
        let list = |items: &[String]| {
            if items.is_empty() {
                "none".to_owned()
            } else {
                items.join(", ")
            }
        };
        let mut out = String::new();
        let _ = writeln!(out, "flatpak: {}", if self.flatpak { "yes" } else { "no" });
        let _ = writeln!(out, "gpu vendors (pci): {}", list(&self.pci_vendors));
        let _ = writeln!(
            out,
            "nvidia host driver: {}",
            self.nvidia_host_version.as_deref().unwrap_or("none")
        );
        if self.flatpak {
            let _ = writeln!(out, "flatpak gl extensions: {}", list(&self.gl_extensions));
        }
        let _ = writeln!(out, "vulkan drivers: {}", list(&self.vulkan_icds));
        let overrides: Vec<String> = self
            .env_overrides
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let _ = writeln!(out, "environment overrides: {}", list(&overrides));
        let issues: Vec<String> = self
            .issues
            .iter()
            .map(GpuEnvironmentIssue::describe)
            .collect();
        let _ = writeln!(out, "issues: {}", list(&issues));
        out
    }
}

/// `nvidia-615-78-08` for driver `615.78.08`: the suffix Flatpak names the
/// NVIDIA GL extension with.
fn nvidia_extension_name(version: &str) -> String {
    format!("nvidia-{}", version.replace('.', "-"))
}

fn nvidia_extension_issue(version: &str, mounted: &[String]) -> Option<GpuEnvironmentIssue> {
    let wanted = nvidia_extension_name(version);
    let found: Vec<String> = mounted
        .iter()
        .filter(|name| name.starts_with("nvidia-"))
        .cloned()
        .collect();
    if found.contains(&wanted) {
        None
    } else if found.is_empty() {
        Some(GpuEnvironmentIssue::NvidiaGlExtensionMissing {
            host_version: version.to_owned(),
        })
    } else {
        Some(GpuEnvironmentIssue::NvidiaGlExtensionMismatch {
            host_version: version.to_owned(),
            found,
        })
    }
}

/// The driver version from the module's banner, e.g. `615.78.08` from
/// `NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  615.78.08  Release Build …`:
/// the first token of digits and at least one dot on the `NVRM` line.
fn parse_nvidia_version(text: &str) -> Option<String> {
    let line = text.lines().find(|line| line.starts_with("NVRM"))?;
    line.split_whitespace()
        .find(|token| {
            token.len() <= NVIDIA_VERSION_MAX
                && token.contains('.')
                && token.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && token.bytes().next().is_some_and(|b| b.is_ascii_digit())
        })
        .map(str::to_owned)
}

fn gl_extensions_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = dir_entries(dir)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !GL_MERGED_DIRS.contains(&name.as_str()))
        .collect();
    names.sort();
    names
}

fn vulkan_icds_in(dirs: &[PathBuf]) -> Vec<String> {
    let mut names: Vec<String> = dirs
        .iter()
        .flat_map(|dir| dir_entries(dir))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    names.dedup();
    names
}

fn dir_entries(dir: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .take(DIR_ENTRIES_MAX)
}

/// Reads a small text file (at most 4 KiB), lossily.
fn read_small(path: &Path) -> Option<String> {
    use std::io::Read as _;
    let mut buf = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_end(&mut buf)
        .ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// One line, control characters replaced, at most [`ENV_VALUE_MAX`] chars.
fn bounded(value: &str) -> String {
    let mut out: String = value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(ENV_VALUE_MAX)
        .collect();
    if value.chars().count() > ENV_VALUE_MAX {
        out.push('…');
    }
    out
}

fn dedup_keep_order(paths: &mut Vec<PathBuf>) {
    let mut seen = Vec::new();
    paths.retain(|path| {
        if seen.contains(path) {
            false
        } else {
            seen.push(path.clone());
            true
        }
    });
}

#[cfg(test)]
mod tests;

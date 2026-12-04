use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use tempfile::{tempdir, TempDir};

use super::*;

const BANNER: &str = "NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  615.78.08  Release Build  (root@g7)  \nGCC version:  gcc version 16.2.1 20260810 (GCC) \n";

/// A fixture tree with the probe's roots under one temporary directory.
struct Fixture {
    dir: TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempdir().expect("temp dir"),
        }
    }

    fn roots(&self) -> GpuProbeRoots {
        let root = self.dir.path();
        GpuProbeRoots {
            nvidia_version: root.join("proc/driver/nvidia/version"),
            gl_extensions: root.join("GL"),
            drm_class: root.join("drm"),
            vulkan_icd_dirs: vec![
                root.join("etc/vulkan/icd.d"),
                root.join("usr/share/vulkan/icd.d"),
            ],
        }
    }

    fn file(&self, relative: &str, contents: &str) -> &Self {
        let path = self.dir.path().join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, contents).expect("write");
        self
    }

    fn dir(&self, relative: &str) -> &Self {
        fs::create_dir_all(self.dir.path().join(relative)).expect("mkdir");
        self
    }

    fn nvidia(&self) -> &Self {
        self.file("proc/driver/nvidia/version", BANNER)
            .file("drm/card1/device/vendor", "0x10de\n")
    }

    fn probe(&self, flatpak: bool) -> GpuEnvironment {
        GpuEnvironment::probe_with(&self.roots(), flatpak, |_| None)
    }
}

#[test]
fn parses_proprietary_and_open_module_banners() {
    assert_eq!(parse_nvidia_version(BANNER).as_deref(), Some("615.78.08"));
    let proprietary =
        "NVRM version: NVIDIA UNIX x86_64 Kernel Module  550.120  Fri Sep 13 10:10:01 UTC 2024\n";
    assert_eq!(
        parse_nvidia_version(proprietary).as_deref(),
        Some("550.120")
    );
    assert_eq!(parse_nvidia_version("GCC version: 1.2.3\n"), None);
    assert_eq!(
        parse_nvidia_version("NVRM version: no numbers here\n"),
        None
    );
    assert_eq!(parse_nvidia_version(""), None);
}

#[test]
fn matching_extension_reports_no_issue() {
    let fixture = Fixture::new();
    fixture
        .nvidia()
        .dir("GL/default")
        .dir("GL/nvidia-615-78-08")
        .dir("GL/vulkan")
        .dir("GL/glvnd");
    let env = fixture.probe(true);
    assert_eq!(env.nvidia_host_version.as_deref(), Some("615.78.08"));
    assert_eq!(env.gl_extensions, ["default", "nvidia-615-78-08"]);
    assert!(env.issues.is_empty());
    assert!(env.nvidia_issue().is_none());
}

#[test]
fn missing_extension_is_reported_with_the_wanted_name() {
    let fixture = Fixture::new();
    fixture.nvidia().dir("GL/default").dir("GL/lib");
    let env = fixture.probe(true);
    let issue = GpuEnvironmentIssue::NvidiaGlExtensionMissing {
        host_version: "615.78.08".to_owned(),
    };
    assert_eq!(env.issues, std::slice::from_ref(&issue));
    assert_eq!(
        issue.wanted_extension(),
        "org.freedesktop.Platform.GL.nvidia-615-78-08"
    );
    assert!(issue.describe().contains("615.78.08"));
}

#[test]
fn lagging_extension_is_a_mismatch() {
    let fixture = Fixture::new();
    fixture
        .nvidia()
        .dir("GL/default")
        .dir("GL/nvidia-610-10-01");
    let env = fixture.probe(true);
    assert_eq!(
        env.issues,
        [GpuEnvironmentIssue::NvidiaGlExtensionMismatch {
            host_version: "615.78.08".to_owned(),
            found: vec!["nvidia-610-10-01".to_owned()],
        }]
    );
}

#[test]
fn native_runs_never_report_extension_issues() {
    let fixture = Fixture::new();
    fixture.nvidia().dir("GL/default");
    let env = fixture.probe(false);
    assert!(env.gl_extensions.is_empty());
    assert!(env.issues.is_empty());
    assert_eq!(env.nvidia_host_version.as_deref(), Some("615.78.08"));
}

#[test]
fn no_nvidia_driver_means_no_issue() {
    let fixture = Fixture::new();
    fixture
        .file("drm/card0/device/vendor", "0x1002\n")
        .dir("GL/default");
    let env = fixture.probe(true);
    assert!(env.nvidia_host_version.is_none());
    assert!(env.issues.is_empty());
    assert!(env.has_non_nvidia_gpu());
}

#[test]
fn vendors_tell_hybrid_from_nvidia_only() {
    let fixture = Fixture::new();
    fixture.nvidia();
    assert!(!fixture.probe(false).has_non_nvidia_gpu());
    fixture.file("drm/card0/device/vendor", "0x1002\n");
    let env = fixture.probe(false);
    assert!(env.has_non_nvidia_gpu());
    assert_eq!(env.pci_vendors, ["0x1002", "0x10de"]);
}

#[test]
fn vulkan_manifests_are_listed_once_in_order() {
    let fixture = Fixture::new();
    fixture
        .file("usr/share/vulkan/icd.d/radeon_icd.x86_64.json", "{}")
        .file("usr/share/vulkan/icd.d/nvidia_icd.json", "{}")
        .file("etc/vulkan/icd.d/nvidia_icd.json", "{}")
        .file("usr/share/vulkan/icd.d/README", "not a manifest");
    assert_eq!(
        fixture.probe(false).vulkan_icds,
        ["nvidia_icd.json", "radeon_icd.x86_64.json"]
    );
}

#[test]
fn set_overrides_are_reported_bounded_and_on_one_line() {
    let fixture = Fixture::new();
    let env: BTreeMap<&str, String> = [
        ("DRI_PRIME", "1".to_owned()),
        ("WGPU_BACKEND", "gl\nvulkan".to_owned()),
        ("VK_ICD_FILENAMES", "x".repeat(400)),
        ("UNRELATED", "ignored".to_owned()),
    ]
    .into_iter()
    .collect();
    let probed = GpuEnvironment::probe_with(&fixture.roots(), false, |key| env.get(key).cloned());
    let keys: Vec<&str> = probed
        .env_overrides
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(keys, ["VK_ICD_FILENAMES", "DRI_PRIME", "WGPU_BACKEND"]);
    let value = |key: &str| {
        probed
            .env_overrides
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .unwrap()
    };
    assert_eq!(value("WGPU_BACKEND"), "gl vulkan");
    assert_eq!(value("VK_ICD_FILENAMES").chars().count(), 201);
}

#[test]
fn missing_roots_probe_to_an_empty_environment() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture.probe(true),
        GpuEnvironment {
            flatpak: true,
            ..GpuEnvironment::default()
        }
    );
}

#[test]
fn report_names_every_section() {
    let fixture = Fixture::new();
    fixture.nvidia().dir("GL/default");
    let report = fixture.probe(true).report();
    for needle in [
        "flatpak: yes",
        "gpu vendors (pci): 0x10de",
        "nvidia host driver: 615.78.08",
        "flatpak gl extensions: default",
        "vulkan drivers: none",
        "environment overrides: none",
        "issues: the Flatpak NVIDIA GL extension for driver 615.78.08 is not installed",
    ] {
        assert!(
            report.contains(needle),
            "{needle:?} missing from:\n{report}"
        );
    }
}

#[test]
fn system_roots_search_etc_then_data_dirs() {
    let roots = GpuProbeRoots::system(Some("/app/share:relative:/usr/share:/usr/share"));
    assert_eq!(
        roots.vulkan_icd_dirs,
        [
            Path::new("/etc/xdg/vulkan/icd.d"),
            Path::new("/etc/vulkan/icd.d"),
            Path::new("/app/share/vulkan/icd.d"),
            Path::new("/usr/share/vulkan/icd.d"),
        ]
    );
    assert!(GpuProbeRoots::system(None)
        .vulkan_icd_dirs
        .contains(&Path::new("/usr/local/share/vulkan/icd.d").to_path_buf()));
}

#[test]
fn real_probe_answers_without_panicking() {
    // Host-dependent; only the contract is checked.
    let _ = GpuEnvironment::probe().report();
}

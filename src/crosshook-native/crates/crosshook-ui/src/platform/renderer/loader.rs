//! Maps a [`Renderer`] to Vulkan/EGL loader environment variables.
//!
//! The CPU renderers need Mesa's lavapipe ICD manifest and its EGL vendor
//! manifest. Both are looked up under the loaders' own data directories
//! (`$XDG_DATA_DIRS`, `/etc`) plus the Flatpak GL extension root, so a
//! missing Mesa driver is reported instead of silently falling through to the
//! GPU.

use std::path::{Path, PathBuf};

use super::Renderer;

/// Vulkan loader: driver manifest list (loader ≥ 1.3.234).
pub const VK_DRIVER_FILES: &str = "VK_DRIVER_FILES";
/// Vulkan loader: driver manifest list (older name, still honoured).
pub const VK_ICD_FILENAMES: &str = "VK_ICD_FILENAMES";
/// The Vulkan loader's driver-list variables, always set together.
pub const VULKAN_KEYS: [&str; 2] = [VK_DRIVER_FILES, VK_ICD_FILENAMES];
/// libglvnd: EGL vendor manifest list.
pub const EGL_VENDOR_FILES: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
/// Mesa: force the software rasterizer.
pub const LIBGL_ALWAYS_SOFTWARE: &str = "LIBGL_ALWAYS_SOFTWARE";
/// gpui: preferred adapter by PCI device id.
pub const ZED_DEVICE_ID: &str = "ZED_DEVICE_ID";

/// Hides every Vulkan driver: the loader finds no manifest at this path.
const NO_VULKAN: &str = "/dev/null";
/// Hides every EGL vendor: libglvnd finds no vendor manifest at this path,
/// so wgpu's GL backend enumerates no adapter.
const NO_GL: &str = "/dev/null";
const DEFAULT_DATA_DIRS: &str = "/usr/local/share:/usr/share";
const MESA_EGL_VENDOR: &str = "glvnd/egl_vendor.d/50_mesa.json";

/// Filesystem lookups the mapping needs, injectable for tests.
pub trait FileProbe {
    /// Whether `path` names an existing regular file.
    fn is_file(&self, path: &Path) -> bool;
}

/// A renderer that cannot be configured on this system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailable {
    /// The renderer that was asked for.
    pub renderer: Renderer,
    /// Human-readable reason (no user paths).
    pub reason: &'static str,
}

/// The `(key, value)` pairs that select `renderer`, given the loaders'
/// `XDG_DATA_DIRS` value. `auto` and `vulkan` set nothing.
pub fn loader_env(
    renderer: Renderer,
    xdg_data_dirs: Option<&str>,
    probe: &impl FileProbe,
) -> Result<Vec<(&'static str, String)>, Unavailable> {
    let no_vulkan = || {
        VULKAN_KEYS
            .into_iter()
            .map(|key| (key, NO_VULKAN.to_owned()))
    };
    let roots = search_roots(xdg_data_dirs);
    Ok(match renderer {
        Renderer::Auto | Renderer::Vulkan => Vec::new(),
        Renderer::Gl => no_vulkan().collect(),
        Renderer::Lavapipe => {
            let icd = find(&roots, &lavapipe_manifests(), probe).ok_or(Unavailable {
                renderer,
                reason: "Mesa lavapipe Vulkan driver (lvp_icd) not found",
            })?;
            // gpui also enumerates GL adapters and ranks a hardware GL one
            // above any CPU adapter, so GL must be software too, or lavapipe
            // would lose to the GPU's GL driver (YAN-866). Without Mesa's EGL
            // vendor manifest, every GL vendor is hidden instead (YAN-2851).
            let egl_vendor = find(&roots, &[MESA_EGL_VENDOR.to_owned()], probe)
                .unwrap_or_else(|| NO_GL.to_owned());
            VULKAN_KEYS
                .into_iter()
                .map(|key| (key, icd.clone()))
                .chain([
                    (EGL_VENDOR_FILES, egl_vendor),
                    (LIBGL_ALWAYS_SOFTWARE, "1".to_owned()),
                ])
                .collect()
        }
        Renderer::LlvmpipeGl => {
            let vendor = find(&roots, &[MESA_EGL_VENDOR.to_owned()], probe).ok_or(Unavailable {
                renderer,
                reason: "Mesa EGL vendor manifest (50_mesa.json) not found",
            })?;
            no_vulkan()
                .chain([
                    (EGL_VENDOR_FILES, vendor),
                    (LIBGL_ALWAYS_SOFTWARE, "1".to_owned()),
                ])
                .collect()
        }
    })
}

/// Loader search roots: `$XDG_DATA_DIRS` (or its default), `/etc`, then the
/// Flatpak GL extension's `share` directory.
fn search_roots(xdg_data_dirs: Option<&str>) -> Vec<PathBuf> {
    let dirs = xdg_data_dirs
        .filter(|dirs| !dirs.trim().is_empty())
        .unwrap_or(DEFAULT_DATA_DIRS);
    let mut roots: Vec<PathBuf> = dirs
        .split(':')
        .filter(|dir| dir.starts_with('/'))
        .map(PathBuf::from)
        .collect();
    roots.push(PathBuf::from("/etc"));
    roots.push(PathBuf::from(format!(
        "/usr/lib/{}-linux-gnu/GL/default/share",
        std::env::consts::ARCH
    )));
    roots.dedup();
    roots
}

fn lavapipe_manifests() -> [String; 2] {
    [
        format!("vulkan/icd.d/lvp_icd.{}.json", std::env::consts::ARCH),
        "vulkan/icd.d/lvp_icd.json".to_owned(),
    ]
}

/// First `root/relative` that exists, as a string.
fn find(roots: &[PathBuf], relatives: &[String], probe: &impl FileProbe) -> Option<String> {
    roots
        .iter()
        .flat_map(|root| relatives.iter().map(move |rel| root.join(rel)))
        .find(|path| probe.is_file(path))
        .map(|path| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct Files(HashSet<PathBuf>);
    impl FileProbe for Files {
        fn is_file(&self, path: &Path) -> bool {
            self.0.contains(path)
        }
    }
    fn files(paths: &[&str]) -> Files {
        Files(paths.iter().map(PathBuf::from).collect())
    }
    fn keys(pairs: &[(&'static str, String)]) -> Vec<&'static str> {
        pairs.iter().map(|(k, _)| *k).collect()
    }

    #[test]
    fn gpu_choices_set_nothing_or_hide_vulkan() {
        let none = files(&[]);
        assert!(loader_env(Renderer::Auto, None, &none).unwrap().is_empty());
        assert!(loader_env(Renderer::Vulkan, None, &none)
            .unwrap()
            .is_empty());
        let gl = loader_env(Renderer::Gl, None, &none).unwrap();
        assert_eq!(keys(&gl), VULKAN_KEYS);
        assert!(gl.iter().all(|(_, v)| v == NO_VULKAN));
    }

    #[test]
    fn lavapipe_uses_the_first_manifest_in_search_order() {
        let arch = std::env::consts::ARCH;
        let late = format!("/usr/share/vulkan/icd.d/lvp_icd.{arch}.json");
        let early = "/opt/share/vulkan/icd.d/lvp_icd.json".to_owned();
        let probe = files(&[late.as_str(), early.as_str()]);
        let pairs = loader_env(Renderer::Lavapipe, Some("/opt/share:/usr/share"), &probe).unwrap();
        assert_eq!(
            keys(&pairs),
            [
                VK_DRIVER_FILES,
                VK_ICD_FILENAMES,
                EGL_VENDOR_FILES,
                LIBGL_ALWAYS_SOFTWARE
            ]
        );
        assert!(pairs[..2].iter().all(|(_, v)| *v == early));
    }

    #[test]
    fn lavapipe_without_mesa_egl_hides_every_gl_driver() {
        // No Mesa EGL vendor manifest: a hardware GL vendor (radeonsi through
        // another manifest, NVIDIA's EGL) would outrank lavapipe, so GL is
        // hidden altogether (YAN-2851).
        let arch = std::env::consts::ARCH;
        let icd = format!("/usr/share/vulkan/icd.d/lvp_icd.{arch}.json");
        let pairs = loader_env(Renderer::Lavapipe, None, &files(&[icd.as_str()])).unwrap();
        assert_eq!(
            pairs,
            vec![
                (VK_DRIVER_FILES, icd.clone()),
                (VK_ICD_FILENAMES, icd),
                (EGL_VENDOR_FILES, NO_GL.to_owned()),
                (LIBGL_ALWAYS_SOFTWARE, "1".to_owned()),
            ]
        );
    }

    #[test]
    fn lavapipe_forces_software_gl_so_a_hardware_gl_adapter_cannot_win() {
        let arch = std::env::consts::ARCH;
        let icd = format!("/usr/share/vulkan/icd.d/lvp_icd.{arch}.json");
        let vendor = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";
        let pairs = loader_env(Renderer::Lavapipe, None, &files(&[icd.as_str(), vendor])).unwrap();
        assert_eq!(
            pairs,
            vec![
                (VK_DRIVER_FILES, icd.clone()),
                (VK_ICD_FILENAMES, icd),
                (EGL_VENDOR_FILES, vendor.to_owned()),
                (LIBGL_ALWAYS_SOFTWARE, "1".to_owned()),
            ]
        );
    }

    #[test]
    fn llvmpipe_gl_hides_vulkan_and_selects_mesa_egl() {
        let probe = files(&["/usr/share/glvnd/egl_vendor.d/50_mesa.json"]);
        let pairs = loader_env(Renderer::LlvmpipeGl, Some(""), &probe).unwrap();
        assert_eq!(
            pairs,
            vec![
                (VK_DRIVER_FILES, NO_VULKAN.to_owned()),
                (VK_ICD_FILENAMES, NO_VULKAN.to_owned()),
                (
                    EGL_VENDOR_FILES,
                    "/usr/share/glvnd/egl_vendor.d/50_mesa.json".to_owned()
                ),
                (LIBGL_ALWAYS_SOFTWARE, "1".to_owned()),
            ]
        );
    }

    #[test]
    fn missing_mesa_manifests_are_unavailable() {
        let none = files(&[]);
        let err = loader_env(Renderer::Lavapipe, None, &none).unwrap_err();
        assert_eq!(err.renderer, Renderer::Lavapipe);
        assert!(loader_env(Renderer::LlvmpipeGl, None, &none).is_err());
    }

    #[test]
    fn relative_data_dirs_are_ignored_and_flatpak_gl_root_is_searched() {
        let roots = search_roots(Some("relative:/usr/share"));
        assert!(!roots.iter().any(|r| r.is_relative()));
        assert!(roots.iter().any(|r| r.ends_with("GL/default/share")));
        assert!(roots.contains(&PathBuf::from("/etc")));
    }
}

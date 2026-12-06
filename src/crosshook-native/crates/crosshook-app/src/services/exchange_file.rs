use std::path::{Path, PathBuf};

use crosshook_core::platform::{
    resolve_picked_host_path_default, resolve_picked_sandbox_path, HostPathError,
};

/// A file chosen for profile exchange. The logical path identifies the
/// file on the host, and a document portal grant can provide sandbox access.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExchangeFile {
    pub(super) host_path: PathBuf,
    pub(super) portal_path: Option<PathBuf>,
}

impl ExchangeFile {
    /// Resolves the host identity from one FileChooser path and retains its
    /// document grant. Both paths come from the same pick.
    pub async fn resolve_pick(path: &str) -> Result<Self, HostPathError> {
        let host_path = resolve_picked_host_path_default(path).await?;
        let access = PathBuf::from(resolve_picked_sandbox_path(path));
        // Non-portal picks resolve to the same path for host and sandbox use.
        let portal_path = (access != host_path).then_some(access);
        Ok(Self {
            host_path,
            portal_path,
        })
    }

    /// Constructs a simulated grant for headless tests. The production
    /// constructor resolves both paths from the FileChooser result.
    #[cfg(feature = "test-seams")]
    pub fn simulated_grant(host_path: PathBuf, portal_path: PathBuf) -> Self {
        Self {
            host_path,
            portal_path: Some(portal_path),
        }
    }

    /// The resolved host path for display, host tools and persistence.
    pub fn host_path(&self) -> &Path {
        &self.host_path
    }

    /// Takes the resolved host path for display, host tools and persistence.
    pub fn into_host_path(self) -> PathBuf {
        self.host_path
    }

    /// The path the sandbox can open for in-process exchange I/O.
    pub fn access_path(&self) -> &Path {
        self.portal_path.as_deref().unwrap_or(&self.host_path)
    }

    /// Takes the path the sandbox can open for in-process exchange I/O.
    pub fn into_access_path(self) -> PathBuf {
        self.portal_path.unwrap_or(self.host_path)
    }
}

impl From<PathBuf> for ExchangeFile {
    fn from(host_path: PathBuf) -> Self {
        Self {
            host_path,
            portal_path: None,
        }
    }
}

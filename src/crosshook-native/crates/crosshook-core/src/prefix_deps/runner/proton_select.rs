//! The one ordered choice of the Proton build winetricks runs with on a
//! prefix: the dependency check, the install, the restore replayed at startup
//! or before an install, and an explicit repair all go through
//! [`resolve_proton_build`].

use std::path::Path;

use super::proton_wine::{proton_build_is_usable, proton_path_from_compat_data};

/// Where a Proton build candidate came from, in the order they are tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtonBuildSource {
    /// The build that set up the prefix (Proton's `config_info`): its Wine
    /// matches the prefix's `.update-timestamp`, so it never "updates" it.
    PrefixBuild,
    /// The profile the operation is for: the checking or installing profile,
    /// or the journal row's (installing) profile of a replayed restore.
    Profile,
    /// The profile asking for an explicit repair. The caller offers it only
    /// when that profile launches in this prefix, never at startup or before
    /// an install.
    RequestingProfile,
}

/// The Proton build [`resolve_proton_build`] picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonBuild {
    /// The build's `proton` launcher or directory.
    pub path: String,
    pub source: ProtonBuildSource,
    /// Both `wine` and `wineserver` exist. `false` only for the last
    /// candidate, kept so the command fails with the specific "no wine and
    /// wineserver" text instead of "set the profile's Proton path".
    pub usable: bool,
}

/// A lazily read Proton path of a profile candidate.
pub type ProtonCandidate<'a> = &'a dyn Fn() -> Option<String>;

/// The Proton build winetricks runs with on `prefix_path` (a compat-data root
/// or its `pfx`), trying in order:
/// 1. the prefix's own build ([`proton_path_from_compat_data`]);
/// 2. `profile`'s build;
/// 3. `requester`'s build, when given (explicit repair only).
///
/// Returns the first usable build. When none is usable, returns the last
/// candidate if it names a build (marked unusable), else `None`: the command
/// then fails closed with `ProtonWineNotFound` or `ProtonRequired`. The
/// prefix's own build is never that fallback. Never the host's system Wine.
/// Blocking (host file tests under Flatpak).
pub fn resolve_proton_build(
    prefix_path: &Path,
    profile: ProtonCandidate<'_>,
    requester: Option<ProtonCandidate<'_>>,
) -> Option<ProtonBuild> {
    let prefix_build = || proton_path_from_compat_data(prefix_path);
    select_proton_build(&prefix_build, profile, requester, &proton_build_is_usable)
}

/// [`resolve_proton_build`] with the prefix candidate and the usability test
/// injected.
pub(crate) fn select_proton_build(
    prefix_build: ProtonCandidate<'_>,
    profile: ProtonCandidate<'_>,
    requester: Option<ProtonCandidate<'_>>,
    is_usable: &dyn Fn(&str) -> bool,
) -> Option<ProtonBuild> {
    let candidates = [
        (ProtonBuildSource::PrefixBuild, Some(prefix_build)),
        (ProtonBuildSource::Profile, Some(profile)),
        (ProtonBuildSource::RequestingProfile, requester),
    ];
    let mut last = None;
    for (source, candidate) in candidates
        .into_iter()
        .filter_map(|(source, candidate)| candidate.map(|candidate| (source, candidate)))
    {
        let build = candidate().map(|path| ProtonBuild {
            usable: is_usable(&path),
            path,
            source,
        });
        if build.as_ref().is_some_and(|build| build.usable) {
            return build;
        }
        last = build;
    }
    last
}

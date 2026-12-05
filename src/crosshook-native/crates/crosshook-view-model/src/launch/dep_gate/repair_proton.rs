//! The Proton build an explicit Windows-version repair runs a winetricks
//! restore with (core `RepairProton`), and the text that names it before the
//! user starts the repair.

/// Where the repair's Proton build comes from (core `RepairProtonSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RepairProtonSource {
    /// The build that set up the prefix; it never updates the prefix.
    PrefixBuild,
    /// The Proton of the profile that installed the dependency.
    InstallProfile,
    /// The Proton of this profile, because the builds above are gone.
    RequestingProfile,
    /// No usable build.
    Missing,
}

/// The Proton build a repair would use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairProton {
    /// Where the build comes from.
    pub source: RepairProtonSource,
    /// The build's directory name (never a path); `None` when `Missing`.
    pub build_name: Option<String>,
    /// The repair first sets the prefix up with this build, which upgrades
    /// the prefix to it (the build that set up the prefix is gone).
    pub sets_up_prefix: bool,
}

/// What [`RepairProton::notice`] adds when the repair sets the prefix up
/// first (core's setup step, YAN-3203).
const SETUP_NOTICE: &str =
    "It first sets the prefix up with this build, which upgrades the prefix to it.";

impl RepairProton {
    /// Text naming the build the repair will use and, when the repair first
    /// sets the prefix up with it, that this upgrades the prefix (else, for
    /// this profile's build, that Wine may update the prefix to it). Fixed
    /// texts around the build's name only (no path).
    #[must_use]
    pub fn notice(&self) -> String {
        let named = |prefix: &str| {
            self.build_name
                .as_deref()
                .map_or_else(String::new, |name| format!("{prefix}“{name}”"))
        };
        match self.source {
            RepairProtonSource::PrefixBuild => format!(
                "The repair uses the Proton build that set up this prefix{}.",
                named(", ")
            ),
            RepairProtonSource::InstallProfile if self.sets_up_prefix => format!(
                "The Proton build that set up this prefix is no longer installed, so the repair \
                 uses the Proton build of the profile that installed the dependency{}. {SETUP_NOTICE}",
                named(", ")
            ),
            RepairProtonSource::InstallProfile => format!(
                "The repair uses the Proton build of the profile that installed the dependency{}.",
                named(", ")
            ),
            RepairProtonSource::RequestingProfile if self.sets_up_prefix => format!(
                "The Proton build that set up this prefix is no longer installed, so the repair \
                 uses this profile's Proton build{}. {SETUP_NOTICE}",
                named(", ")
            ),
            RepairProtonSource::RequestingProfile => format!(
                "The Proton build that set up this prefix is no longer installed, so the repair \
                 uses this profile's Proton build{}. Wine may update the prefix to this build.",
                named(", ")
            ),
            RepairProtonSource::Missing => "No installed Proton build is available for this \
                 repair. Set and save a Proton version on this profile, then retry."
                .to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proton(source: RepairProtonSource, name: Option<&str>) -> RepairProton {
        RepairProton {
            source,
            build_name: name.map(str::to_owned),
            sets_up_prefix: false,
        }
    }

    // YAN-3203: the confirm text says plainly that the repair upgrades the
    // prefix.
    #[test]
    fn a_repair_that_sets_the_prefix_up_says_it_upgrades_the_prefix() {
        for (source, whose) in [
            (
                RepairProtonSource::RequestingProfile,
                "this profile's Proton build",
            ),
            (
                RepairProtonSource::InstallProfile,
                "the profile that installed the dependency",
            ),
        ] {
            let text = RepairProton {
                sets_up_prefix: true,
                ..proton(source, Some("GE-Proton11-16"))
            }
            .notice();
            assert!(text.contains("no longer installed"), "{text}");
            assert!(text.contains(whose), "{text}");
            assert!(
                text.ends_with(&format!("“GE-Proton11-16”. {SETUP_NOTICE}")),
                "{text}"
            );
            assert!(!text.contains("may update"), "{text}");
        }
    }

    #[test]
    fn requesting_profile_notice_names_the_build_and_warns_about_an_update() {
        let text = proton(
            RepairProtonSource::RequestingProfile,
            Some("GE-Proton11-16"),
        )
        .notice();
        assert!(text.contains("“GE-Proton11-16”"), "{text}");
        assert!(text.contains("this profile's Proton build"), "{text}");
        assert!(text.contains("may update the prefix"), "{text}");
    }

    #[test]
    fn prefix_and_install_profile_notices_name_the_build_without_a_warning() {
        for source in [
            RepairProtonSource::PrefixBuild,
            RepairProtonSource::InstallProfile,
        ] {
            let text = proton(source, Some("Proton 9.0")).notice();
            assert!(text.contains("“Proton 9.0”"), "{text}");
            assert!(!text.contains("update"), "{text}");
        }
    }

    #[test]
    fn missing_notice_says_what_to_fix() {
        let text = proton(RepairProtonSource::Missing, None).notice();
        assert!(
            text.contains("Set and save a Proton version on this profile"),
            "{text}"
        );
    }

    #[test]
    fn a_build_without_a_name_reads_as_one_clean_sentence() {
        assert_eq!(
            proton(RepairProtonSource::PrefixBuild, None).notice(),
            "The repair uses the Proton build that set up this prefix."
        );
        let text = proton(RepairProtonSource::RequestingProfile, None).notice();
        assert!(text.contains("this profile's Proton build. Wine"), "{text}");
        assert!(!text.contains('“'), "{text}");
    }
}

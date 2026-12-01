//! Where Classic opens: the `--route=hero:<profile>:<tab>` argument of the coexistence handoff.
//!
//! The native UI builds the argument ([`StartRoute::to_arg`]) and Classic parses it
//! ([`StartRoute::from_args`]). The value is untrusted: it becomes a [`StartRoute`] only when
//! the tab is one of [`StartTab::ALL`] and the profile passes the profile name rules.
//! Anything else is no route, and Classic opens its Library. Whether the profile still exists
//! is checked later, against the profile store, by the startup report.
//!
//! Runtime-only: nothing is stored.

use std::ffi::OsString;

use crosshook_core::profile::ProfileStore;
use serde::Serialize;

const FLAG: &str = "--route";
const HERO: &str = "hero";

/// Longest accepted route value in bytes: a profile is a file name (at most 255 bytes).
const VALUE_MAX: usize = 320;

/// A Hero Detail tab of Classic (`HeroDetailTabId` in `hero-detail-model.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartTab {
    /// Overview.
    Overview,
    /// Profiles.
    Profiles,
    /// Launch options.
    LaunchOptions,
    /// Trainer.
    Trainer,
    /// History.
    History,
    /// Compatibility.
    Compatibility,
}

impl StartTab {
    /// Every tab.
    pub const ALL: [Self; 6] = [
        Self::Overview,
        Self::Profiles,
        Self::LaunchOptions,
        Self::Trainer,
        Self::History,
        Self::Compatibility,
    ];

    /// Stable id, as the argument and the startup report spell it.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Profiles => "profiles",
            Self::LaunchOptions => "launch-options",
            Self::Trainer => "trainer",
            Self::History => "history",
            Self::Compatibility => "compatibility",
        }
    }

    /// The tab with exactly this id (case-sensitive, no trimming).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }
}

/// A game's Hero Detail at a tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartRoute {
    profile: String,
    tab: StartTab,
}

impl StartRoute {
    /// Hero Detail of `profile` at `tab`, or `None` when `profile` is not a canonical profile
    /// name (no surrounding spaces, path separators, `:` or control characters).
    pub fn hero(profile: &str, tab: StartTab) -> Option<Self> {
        let canonical = ProfileStore::validate_profile_name(profile).ok()?;
        (canonical == profile).then_some(Self {
            profile: canonical,
            tab,
        })
    }

    /// The profile (library card) to open.
    pub fn profile(&self) -> &str {
        &self.profile
    }

    /// The tab to open.
    pub fn tab(&self) -> StartTab {
        self.tab
    }

    /// The one process argument that carries this route.
    pub fn to_arg(&self) -> String {
        format!("{FLAG}={HERO}:{}:{}", self.profile, self.tab.id())
    }

    /// The route in `args` (without the program name), as `--route=<value>` or
    /// `--route <value>`. Other arguments are ignored; a malformed, repeated or non-UTF-8 route
    /// is `None`.
    pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Option<Self> {
        let mut args = args.into_iter();
        let mut route = None;
        while let Some(arg) = args.next() {
            // Lossy only recognizes the flag; the value must be valid UTF-8.
            let lossy = arg.to_string_lossy();
            let value = if lossy == FLAG {
                args.next()?.into_string().ok()?
            } else if lossy.starts_with("--route=") {
                arg.to_str()?.strip_prefix("--route=")?.to_owned()
            } else {
                continue;
            };
            if route.is_some() {
                return None;
            }
            route = Some(Self::parse(&value)?);
        }
        route
    }

    fn parse(value: &str) -> Option<Self> {
        if value.len() > VALUE_MAX {
            return None;
        }
        let (profile, tab) = value
            .strip_prefix(HERO)?
            .strip_prefix(':')?
            .rsplit_once(':')?;
        Self::hero(profile, StartTab::from_id(tab)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    fn parse(args: &[&str]) -> Option<StartRoute> {
        StartRoute::from_args(args.iter().map(OsString::from))
    }

    #[test]
    fn every_tab_round_trips_through_the_argument() {
        for tab in StartTab::ALL {
            for profile in ["elden-ring", "Ori & Will; $(id) `x` 'q' 日本", "--route=x"] {
                let route = StartRoute::hero(profile, tab).expect("valid name");
                assert_eq!(parse(&[&route.to_arg()]), Some(route.clone()));
                assert_eq!((route.profile(), route.tab()), (profile, tab));
            }
            assert_eq!(serde_json::to_value(tab).unwrap(), tab.id());
        }
    }

    #[test]
    fn both_forms_parse_and_other_arguments_are_ignored() {
        let expected = StartRoute::hero("elden", StartTab::History);
        assert!(expected.is_some());
        assert_eq!(parse(&["--route", "hero:elden:history"]), expected);
        assert_eq!(parse(&["-x", "--route=hero:elden:history", "y"]), expected);
        assert_eq!(parse(&["hero:elden:history", "--routes=x"]), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn malformed_and_hostile_values_are_no_route() {
        let long = format!("hero:{}:history", "a".repeat(VALUE_MAX));
        for value in [
            "",
            "hero",
            "hero:",
            "hero::history",
            "hero:elden",
            "hero:elden:",
            "hero:elden:settings",
            "hero:elden:History",
            "hero:elden: history",
            "library",
            "Hero:elden:history",
            "heroelden:history",
            "hero: elden:history",
            "hero:a:b:history",
            "hero:../../etc/passwd:history",
            "hero:..:history",
            "hero:/etc/passwd:history",
            "hero:a\\b:history",
            "hero:a\nb:history",
            "hero:a\0b:history",
            "hero:\u{1b}[31m:history",
            "hero:<script>alert(1)</script>:history",
            "hero:a?b:history",
            "hero:\"a\":history",
            &long,
        ] {
            assert_eq!(parse(&[&format!("--route={value}")]), None, "{value:?}");
            assert_eq!(parse(&["--route", value]), None, "{value:?}");
        }
    }

    #[test]
    fn a_missing_repeated_or_non_utf8_route_is_no_route() {
        let valid = "--route=hero:elden:history";
        assert_eq!(parse(&["--route"]), None);
        assert_eq!(parse(&[valid, valid]), None);
        assert_eq!(parse(&[valid, "--route"]), None);
        let bytes = OsString::from_vec(b"--route=hero:\xff:history".to_vec());
        assert_eq!(StartRoute::from_args([bytes]), None);
        let value = OsString::from_vec(b"hero:\xff:history".to_vec());
        assert_eq!(StartRoute::from_args(["--route".into(), value]), None);
        // A non-UTF-8 argument that is not the route is ignored like any other.
        let other = OsString::from_vec(b"\xff".to_vec());
        assert!(StartRoute::from_args([other, valid.into()]).is_some());
    }

    #[test]
    fn names_the_profile_store_rejects_build_no_route() {
        for name in ["", " elden", "a:b", "a/b", ".."] {
            assert_eq!(StartRoute::hero(name, StartTab::Trainer), None, "{name:?}");
        }
    }
}

//! Typed native counterparts of the Classic palette commands.

use crate::bridge::PALETTE_RECENT_MAX;

use super::Route;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Route(Route),
    LaunchProfile,
    EditProfile,
    Shortcuts,
    SetupWizard,
    ClearRecent,
    Back,
    Forward,
}

#[derive(Clone, Copy)]
pub(super) struct Command {
    pub id: &'static str,
    title: &'static str,
    keywords: &'static str,
    pub action: Action,
}

use Action::{ClearRecent, EditProfile, LaunchProfile, SetupWizard, Shortcuts};

macro_rules! route {
    ($id:literal, $route:ident, $title:literal, $keywords:literal) => {
        Command {
            id: concat!("route:", $id),
            title: concat!("Go to ", $title),
            keywords: $keywords,
            action: Action::Route(Route::$route),
        }
    };
}

const COMMANDS: &[Command] = &[
    route!("library", Library, "Library", "games browse favorites"),
    route!("install", Install, "Install & Run", "setup exe msi"),
    route!(
        "community",
        Community,
        "Browse",
        "community taps shared profiles"
    ),
    route!("discover", Discover, "Discover", "search trainers"),
    route!(
        "compatibility",
        Compatibility,
        "Compatibility",
        "proton trainer"
    ),
    route!(
        "settings",
        Settings,
        "Settings",
        "preferences configuration"
    ),
    route!("health", Health, "Health", "diagnostics dashboard"),
    route!(
        "host-tools",
        HostTools,
        "Host Tools",
        "dependencies readiness"
    ),
    route!(
        "proton-manager",
        ProtonManager,
        "Proton Manager",
        "proton compatibility tool"
    ),
    Command {
        id: "profile:launch-current",
        title: "Launch",
        keywords: "run active profile launch options",
        action: LaunchProfile,
    },
    Command {
        id: "profile:edit-current",
        title: "Edit",
        keywords: "profiles active profile details",
        action: EditProfile,
    },
    Command {
        id: "history:back",
        title: super::actions::NavigateBack::LABEL,
        keywords: "previous page history",
        action: Action::Back,
    },
    Command {
        id: "history:forward",
        title: super::actions::NavigateForward::LABEL,
        keywords: "next page history",
        action: Action::Forward,
    },
    Command {
        id: "setup:wizard",
        title: "Run setup wizard",
        keywords: "onboarding first run add game new profile",
        action: SetupWizard,
    },
    Command {
        id: "help:shortcuts",
        title: "Keyboard shortcuts",
        keywords: "help bindings controller gamepad",
        action: Shortcuts,
    },
    Command {
        id: "palette:clear-recent",
        title: "Clear recent",
        keywords: "history reset",
        action: ClearRecent,
    },
];

impl Command {
    pub fn title(self, profile: Option<&str>) -> String {
        match (self.action, profile) {
            (LaunchProfile | EditProfile, Some(profile)) => format!("{} {profile}", self.title),
            _ => self.title.to_owned(),
        }
    }

    pub fn enabled(self, history: (bool, bool)) -> bool {
        match self.action {
            Action::Back => history.0,
            Action::Forward => history.1,
            _ => true,
        }
    }

    fn available(self, scope: Scope<'_>) -> bool {
        match self.action {
            LaunchProfile | EditProfile => scope.profile.is_some(),
            SetupWizard => scope.setup_wizard,
            _ => true,
        }
    }
}

/// What the palette can offer right now: the active profile (Launch and Edit name it) and
/// whether the shell hosts the onboarding wizard (Run setup wizard).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Scope<'a> {
    pub profile: Option<&'a str>,
    pub setup_wizard: bool,
}

pub(crate) fn known(id: &str) -> bool {
    COMMANDS.iter().any(|command| command.id == id) && id != "palette:clear-recent"
}

pub(super) fn remember(recent: &mut Vec<String>, id: &str) {
    recent.retain(|entry| entry != id);
    recent.insert(0, id.to_owned());
    recent.truncate(PALETTE_RECENT_MAX);
}

pub(super) fn matching(query: &str, scope: Scope<'_>, recent: &[String]) -> Vec<Command> {
    let profile = scope.profile;
    let query = query.to_lowercase();
    let terms: Vec<_> = query.split_whitespace().collect();
    let mut commands: Vec<_> = COMMANDS
        .iter()
        .copied()
        .filter(|command| command.available(scope))
        .filter_map(|command| {
            let title = command.title(profile).to_lowercase();
            let score = terms.iter().try_fold(0, |total, term| {
                score(&title, command.keywords, term).map(|value| total + value)
            })?;
            let recency = recent.iter().position(|id| id == command.id);
            Some(((score, recency.unwrap_or(usize::MAX)), command))
        })
        .collect();
    commands.sort_by_key(|&(rank, _)| rank);
    commands.into_iter().map(|(_, command)| command).collect()
}

fn score(title: &str, keywords: &str, term: &str) -> Option<usize> {
    if title.split_whitespace().any(|word| word.starts_with(term)) {
        return Some(0);
    }
    if title.contains(term) {
        return Some(1);
    }
    if keywords.contains(term) {
        return Some(2);
    }

    // Prefer compact subsequences within the title.
    let mut wanted = term.chars().peekable();
    let mut start = None;
    for (index, character) in title.chars().enumerate() {
        if wanted.peek() == Some(&character) {
            wanted.next();
            let start = *start.get_or_insert(index);
            if wanted.peek().is_none() {
                return Some(3 + index - start);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_profile(profile: &str) -> Scope<'_> {
        Scope {
            profile: Some(profile),
            setup_wizard: false,
        }
    }

    #[test]
    fn classic_registry_maps_every_command() {
        let expected = [
            ("route:library", Action::Route(Route::Library)),
            ("route:install", Action::Route(Route::Install)),
            ("route:community", Action::Route(Route::Community)),
            ("route:discover", Action::Route(Route::Discover)),
            ("route:compatibility", Action::Route(Route::Compatibility)),
            ("route:settings", Action::Route(Route::Settings)),
            ("route:health", Action::Route(Route::Health)),
            ("route:host-tools", Action::Route(Route::HostTools)),
            ("route:proton-manager", Action::Route(Route::ProtonManager)),
            ("profile:launch-current", LaunchProfile),
            ("profile:edit-current", EditProfile),
        ];
        let classic = include_str!("../../../../src/lib/commands.ts");
        for (id, action) in expected {
            let entry = COMMANDS.iter().find(|entry| entry.id == id).unwrap();
            assert_eq!(entry.action, action);
            let source_id = id.strip_prefix("route:").unwrap_or(id);
            assert!(classic.contains(source_id));
        }
        assert_eq!(
            matching("", Scope::default(), &[]).len(),
            expected.len() + 2
        );
    }

    #[test]
    fn recency_keeps_ten_distinct_commands_and_orders_the_empty_query() {
        let mut recent = Vec::new();
        for command in COMMANDS.iter().filter(|command| known(command.id)) {
            remember(&mut recent, command.id);
        }
        remember(&mut recent, "route:host-tools");

        assert_eq!(recent.len(), 10);
        assert_eq!(recent[0], "route:host-tools");
        assert_eq!(
            recent.iter().filter(|id| *id == "route:host-tools").count(),
            1
        );
        let found = matching(
            "",
            Scope {
                profile: Some("Example"),
                setup_wizard: true,
            },
            &recent,
        );
        assert!(found
            .iter()
            .take(10)
            .map(|command| command.id)
            .eq(recent.iter()));
        assert!(!known("route:removed"));
    }

    #[test]
    fn fuzzy_ranking_prefers_titles_then_keywords_then_subsequences() {
        let ids = |query| {
            matching(query, with_profile("Example"), &[])
                .into_iter()
                .map(|command| command.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("browse")[0], "route:community");
        assert_eq!(ids("Prtn mgr")[0], "route:proton-manager");
        assert_eq!(ids("edit example"), ["profile:edit-current"]);
        assert!(ids("zzzzzzz").is_empty());
    }

    #[test]
    fn run_setup_wizard_is_offered_only_when_the_shell_hosts_the_wizard() {
        let ids = |setup_wizard| {
            matching(
                "setup wizard",
                Scope {
                    profile: None,
                    setup_wizard,
                },
                &[],
            )
            .into_iter()
            .map(|command| command.id)
            .collect::<Vec<_>>()
        };
        assert_eq!(ids(true), ["setup:wizard"]);
        assert!(ids(false).is_empty());

        let wizard = COMMANDS
            .iter()
            .find(|command| command.id == "setup:wizard")
            .unwrap();
        assert_eq!(wizard.action, SetupWizard);
        assert_eq!(wizard.title(Some("Example")), "Run setup wizard");
        assert!(wizard.enabled((false, false)));
        assert!(known("setup:wizard"), "it is remembered as recent");
        let onboarding = Scope {
            profile: None,
            setup_wizard: true,
        };
        assert_eq!(
            matching("onboarding", onboarding, &[])[0].id,
            "setup:wizard"
        );
    }
}

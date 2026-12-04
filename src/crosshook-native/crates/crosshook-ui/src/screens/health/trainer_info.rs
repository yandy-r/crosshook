//! The offline trainer dialog, opened from a profile's offline badge (Classic
//! `OfflineTrainerInfoModal`, widened by M4-04): the trainer type and what it means
//! offline, what limits this profile, the vendor's offline setup (Aurora, WeMod), the
//! offline requirements, trainer hash verification, Copy details and the guide link.
//!
//! It reads the page's view-model on every draw, so the trainer catalog and a hash
//! result show as they arrive. Copy goes through the clipboard adapter and the guide
//! through the allow-listed link opener.

use std::rc::Rc;

use crosshook_view_model::health::offline::{
    self, badge_text, HashCheck, OfflineReport, TrainerType,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{
    DialogRole, DismissPolicy, ModalCx, ModalId, ModalSpec, Overlays, ToastSpec,
};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, WeakEntity, Window,
};

use super::HealthScreen;
use crate::platform::clipboard::Clipboard;
use crate::platform::links::{open_link, ExternalLinks};
use crate::screens::profiles::dialogs;

/// Button suffixes (`overlay.<id>.<suffix>`).
pub const VERIFY: &str = "verify";
pub const COPY: &str = "copy";
pub const GUIDE: &str = "guide";
pub const CLOSE: &str = "close";

/// The user guide to offline trainers (an allow-listed host).
pub const GUIDE_URL: &str =
    "https://github.com/yandy-r/crosshook/blob/main/docs/features/offline-trainers.doc.md";

/// Dialog title.
const TITLE: &str = "Offline trainer info";

const REQUIREMENTS: &str = "An offline launch needs the trainer and game executables, a \
     configured Proton and an existing prefix. A score of 80 or more counts as offline \
     ready; trainers that need the network, and some trainer types, are capped lower.";
const HASH_HELP: &str = "CrossHook records the SHA-256 of the trainer file so it can tell \
     when the file changed. Verify after updating a trainer, so offline checks stay green.";
const AURORA_DECK: &str = "Online only on Steam Deck. Aurora offline license keys are tied \
     to Windows hardware IDs. Expect to run Aurora online on this device, or use a desktop \
     Windows PC for offline key activation.";
const AURORA: &str = "On desktop Linux, Aurora can work offline after you activate offline \
     keys from Aurora on Windows (or a Windows VM) for the same trainer build, then copy the \
     license bundle into your Wine prefix if Aurora expects it there.";
const AURORA_STEPS: [&str; 4] = [
    "1. Open Aurora on Windows with the same trainer version and sign in if required.",
    "2. Use Aurora's offline / export key flow to generate device-bound keys.",
    "3. Copy any exported license or config files into the prefix path configured in this \
     profile.",
    "4. Launch from CrossHook; hash verification helps confirm the trainer binary matches.",
];
const WEMOD: &str = "WeMod may require periodic online checks for some titles. For best \
     offline results, prefer trainers marked as fully offline-capable in the catalog, and \
     keep the trainer binary unchanged so hash checks stay green.";

/// What the dialog shows, read from the page at each draw.
#[derive(Clone, Debug)]
struct Info {
    name: String,
    readiness: Option<OfflineReport>,
    trainer: Option<TrainerType>,
    catalog_loaded: bool,
    catalog_failed: bool,
    steam_deck: bool,
    hash: HashState,
}

#[derive(Clone, Debug)]
enum HashState {
    Unchecked,
    Running,
    Done(Result<HashCheck, ServiceError>),
}

impl Info {
    fn read(screen: &HealthScreen, name: &str) -> Self {
        let vm = &screen.vm;
        let scanned = vm.offline_for(name);
        let readiness = vm
            .report(name)
            .and_then(|report| offline::merged(report, scanned))
            .or_else(|| scanned.cloned());
        let trainer = readiness
            .as_ref()
            .and_then(|r| vm.trainer_type(&r.trainer_type))
            .cloned();
        let hash = match vm.hash_check(name) {
            None => HashState::Unchecked,
            Some(None) => HashState::Running,
            Some(Some(result)) => HashState::Done(result.clone()),
        };
        Self {
            name: name.to_owned(),
            readiness,
            trainer,
            catalog_loaded: vm.trainer_catalog_loaded(),
            catalog_failed: vm.trainer_catalog_failed(),
            steam_deck: vm.steam_deck(),
            hash,
        }
    }

    fn trainer_line(&self) -> String {
        match (&self.trainer, &self.readiness) {
            (Some(t), _) => format!(
                "{}: {}",
                sanitize(&t.display_name, 60, "Trainer"),
                t.capability_text()
            ),
            (None, Some(r)) if self.catalog_failed => format!(
                "Trainer type: {}. Its details could not be loaded; close and reopen this \
                 dialog to retry.",
                sanitize(&r.trainer_type, 40, "unknown")
            ),
            (None, Some(r)) if !self.catalog_loaded => {
                format!(
                    "Trainer type: {} (loading details…)",
                    sanitize(&r.trainer_type, 40, "unknown")
                )
            }
            (None, Some(r)) => format!(
                "Trainer type: {}. Offline support is unknown.",
                sanitize(&r.trainer_type, 40, "unknown")
            ),
            (None, None) => "No offline readiness has been checked for this profile.".to_owned(),
        }
    }

    /// The vendor's offline setup: Classic's two help texts.
    fn vendor(&self) -> Vec<&'static str> {
        match self.trainer.as_ref().and_then(|t| t.info_modal.as_deref()) {
            Some("aurora_offline_setup") if self.steam_deck => vec![AURORA_DECK],
            Some("aurora_offline_setup") => {
                let mut lines = vec![AURORA];
                lines.extend(AURORA_STEPS);
                lines
            }
            Some("wemod_offline_info") => vec![WEMOD],
            _ => Vec::new(),
        }
    }

    fn hash_line(&self) -> String {
        match &self.hash {
            HashState::Unchecked => "Not verified in this session.".to_owned(),
            HashState::Running => "Verifying…".to_owned(),
            HashState::Done(Ok(check)) => format!(
                "SHA-256 {} · {} bytes · {}",
                sanitize(&check.hash, 64, ""),
                check.file_size,
                if check.uncached {
                    "not stored (metadata database unavailable)"
                } else if check.from_cache {
                    "unchanged since the last check"
                } else {
                    "recorded now"
                }
            ),
            HashState::Done(Err(error)) => hash_error(error).to_owned(),
        }
    }

    /// Plain text for Copy details.
    fn copy_text(&self) -> String {
        let mut lines = vec![format!("Profile: {}", sanitize(&self.name, 80, "Unnamed"))];
        if let Some(r) = &self.readiness {
            lines.push(format!("Offline readiness: {}", badge_text(Some(r), false)));
            if !r.readiness_state.is_empty() {
                lines.push(format!("State: {}", sanitize(&r.readiness_state, 40, "")));
            }
            for reason in &r.blocking_reasons {
                lines.push(format!("Blocking: {}", sanitize(reason, 300, "")));
            }
        }
        lines.push(self.trainer_line());
        lines.push(format!("Trainer hash: {}", self.hash_line()));
        lines.join("\n")
    }
}

/// Fixed, path-free text for a failed hash check.
fn hash_error(error: &ServiceError) -> &'static str {
    match error.kind {
        ServiceErrorKind::Validation { .. } => "This profile has no trainer path to verify.",
        ServiceErrorKind::NotFound => {
            "The trainer file is missing or unreadable, or the profile no longer exists."
        }
        ServiceErrorKind::Unavailable => {
            "Hash checks need the metadata store, which is unavailable."
        }
        _ => "The trainer hash could not be verified.",
    }
}

/// Opens the dialog for profile `name`; `None` when the overlay stack is full.
pub(super) fn open(
    screen: WeakEntity<HealthScreen>,
    name: String,
    clipboard: Rc<dyn Clipboard>,
    links: Rc<dyn ExternalLinks>,
    overlays: &Overlays,
    cx: &mut App,
) -> Option<ModalId> {
    let spec = ModalSpec::new(TITLE)
        .role(DialogRole::Dialog)
        .dismiss(DismissPolicy::DIALOG)
        .description(&format!(
            "Offline readiness and trainer details for {}",
            sanitize(&name, 80, "this profile")
        ))
        .initial_focus(CLOSE);
    let weak_overlays = overlays.downgrade();
    let content =
        move |mcx: &ModalCx, focus: &mut FocusLayer, window: &mut Window, cx: &mut App| {
            let theme = Theme::global(cx).clone();
            let Some(info) = screen.upgrade().map(|s| Info::read(s.read(cx), &name)) else {
                return div().into_any_element();
            };
            let mut buttons = Vec::new();
            {
                let (screen, name) = (screen.clone(), name.clone());
                buttons.push(dialogs::button(
                    mcx,
                    focus,
                    VERIFY,
                    "Verify trainer hash",
                    ButtonVariant::Secondary,
                    !matches!(info.hash, HashState::Running),
                    move |_, cx| {
                        _ = screen.update(cx, |s, cx| s.verify_hash(name.clone(), cx));
                    },
                    window,
                    cx,
                ));
            }
            {
                let (clipboard, weak_overlays, text) =
                    (clipboard.clone(), weak_overlays.clone(), info.copy_text());
                buttons.push(dialogs::button(
                    mcx,
                    focus,
                    COPY,
                    "Copy details",
                    ButtonVariant::Secondary,
                    true,
                    move |_, cx| {
                        clipboard.write_text(&text, cx);
                        if let Some(overlays) = weak_overlays.upgrade() {
                            overlays.toast(ToastSpec::success("Offline details copied"), cx);
                        }
                    },
                    window,
                    cx,
                ));
            }
            {
                let (links, weak_overlays) = (links.clone(), weak_overlays.clone());
                buttons.push(dialogs::button(
                    mcx,
                    focus,
                    GUIDE,
                    "Offline trainer guide",
                    ButtonVariant::Secondary,
                    true,
                    move |_, cx| {
                        if let Some(overlays) = weak_overlays.upgrade() {
                            open_link(links.clone(), &overlays, GUIDE_URL, cx).detach();
                        }
                    },
                    window,
                    cx,
                ));
            }
            {
                let (weak_overlays, id) = (weak_overlays.clone(), mcx.id);
                buttons.push(dialogs::button(
                    mcx,
                    focus,
                    CLOSE,
                    "Close",
                    ButtonVariant::Primary,
                    true,
                    move |_, cx| {
                        if let Some(overlays) = weak_overlays.upgrade() {
                            overlays.close(id, cx);
                        }
                    },
                    window,
                    cx,
                ));
            }
            dialogs::frame(&theme, TITLE, body(&theme, &info), buttons)
        };
    overlays.open_modal(spec, content, cx)
}

fn text(theme: &Theme, role: TextRole, value: impl Into<gpui::SharedString>) -> AnyElement {
    styles::text(theme, role)
        .apply(div())
        .child(value.into())
        .into_any_element()
}

fn section(theme: &Theme, title: &'static str, lines: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(text(theme, TextRole::Body, title))
        .children(lines)
        .into_any_element()
}

fn body(theme: &Theme, info: &Info) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    let mut profile = vec![text(
        theme,
        TextRole::Muted,
        sanitize(&info.name, 80, "Unnamed profile"),
    )];
    if let Some(r) = &info.readiness {
        profile.push(text(
            theme,
            TextRole::Muted,
            format!("Offline readiness: {}", badge_text(Some(r), false)),
        ));
    }
    rows.push(section(theme, "Profile", profile));
    rows.push(section(
        theme,
        "Trainer type",
        vec![text(theme, TextRole::Muted, info.trainer_line())],
    ));
    if let Some(r) = info
        .readiness
        .as_ref()
        .filter(|r| !r.blocking_reasons.is_empty())
    {
        rows.push(section(
            theme,
            "What limits offline use",
            r.blocking_reasons
                .iter()
                .map(|reason| {
                    text(
                        theme,
                        TextRole::Muted,
                        format!("• {}", sanitize(reason, 300, "")),
                    )
                })
                .collect(),
        ));
    }
    let vendor = info.vendor();
    if !vendor.is_empty() {
        rows.push(section(
            theme,
            "Vendor setup",
            vendor
                .into_iter()
                .map(|line| text(theme, TextRole::Muted, line))
                .collect(),
        ));
    }
    rows.push(section(
        theme,
        "Offline requirements",
        vec![text(theme, TextRole::Muted, REQUIREMENTS)],
    ));
    rows.push(
        div()
            .debug_selector(|| "health.trainer-info.hash".to_owned())
            .child(section(
                theme,
                "Trainer hash",
                vec![
                    text(theme, TextRole::Muted, HASH_HELP),
                    text(theme, TextRole::Mono, info.hash_line()),
                ],
            ))
            .into_any_element(),
    );
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(trainer: Option<TrainerType>, steam_deck: bool) -> Info {
        Info {
            name: "p".into(),
            readiness: Some(OfflineReport {
                score: 85,
                trainer_type: "aurora".into(),
                blocking_reasons: vec!["Trainer hash not verified".into()],
                ..OfflineReport::default()
            }),
            trainer,
            catalog_loaded: true,
            catalog_failed: false,
            steam_deck,
            hash: HashState::Unchecked,
        }
    }

    fn aurora() -> TrainerType {
        TrainerType {
            id: "aurora".into(),
            display_name: "Aurora".into(),
            offline_capability: "conditional_key".into(),
            info_modal: Some("aurora_offline_setup".into()),
            ..TrainerType::default()
        }
    }

    #[test]
    fn aurora_help_follows_classic_with_the_steam_deck_variant() {
        assert_eq!(info(Some(aurora()), true).vendor(), [AURORA_DECK]);
        let desktop = info(Some(aurora()), false).vendor();
        assert_eq!(desktop.len(), 5);
        assert_eq!(desktop[0], AURORA);
        assert!(info(None, false).vendor().is_empty());
    }

    #[test]
    fn copy_details_carry_readiness_trainer_and_hash() {
        let mut i = info(Some(aurora()), false);
        i.hash = HashState::Done(Err(ServiceError::new(ServiceErrorKind::NotFound, "/x")));
        let text = i.copy_text();
        assert!(
            text.contains("Offline readiness: Offline Ready 85"),
            "{text}"
        );
        assert!(
            text.contains("Blocking: Trainer hash not verified"),
            "{text}"
        );
        assert!(
            text.contains("Aurora: Works offline after offline keys"),
            "{text}"
        );
        assert!(
            text.contains("The trainer file is missing or unreadable"),
            "{text}"
        );
        assert!(!text.contains("/x"), "errors stay path-free");
    }

    #[test]
    fn hash_line_says_when_no_baseline_was_stored() {
        let mut i = info(None, false);
        let check = |from_cache, uncached| HashCheck {
            hash: "ab12".into(),
            from_cache,
            file_size: 4,
            uncached,
        };
        i.hash = HashState::Done(Ok(check(false, true)));
        assert!(
            i.hash_line()
                .ends_with("not stored (metadata database unavailable)"),
            "{}",
            i.hash_line()
        );
        i.hash = HashState::Done(Ok(check(false, false)));
        assert!(i.hash_line().ends_with("recorded now"));
        i.hash = HashState::Done(Ok(check(true, false)));
        assert!(i.hash_line().ends_with("unchanged since the last check"));
    }
}

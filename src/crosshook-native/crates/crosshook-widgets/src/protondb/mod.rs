//! [`ProtonDbCard`]: the ProtonDB guidance card (Classic `ProtonDbLookupCard.tsx`): the tier badge
//! (and a stale badge), the summary, the banner, Open in ProtonDB and Refresh, the community
//! recommendation groups with Copy and "Apply Suggested Env Vars", and the smart suggestions with
//! Enable / Apply / Overwrite and Dismiss. [`OverwriteDialog`] is the body of the confirmation
//! modal for conflicting variables.
//!
//! - **Stateless.** The card is built every frame from a [`ProtonDbGuidance`] (plain data from
//!   `crosshook-view-model`), the screen's own facts ([`ProtonDbCard::editable`],
//!   [`ProtonDbCard::can_open`], [`ProtonDbCard::trainer_version`]) and `on_*` callbacks that turn
//!   a click into the screen's intent. It never calls a service and does no I/O.
//! - **Lookup-only.** A control without a callback is not drawn. A screen that only shows the
//!   lookup (Hero Detail, the install review) sets no `on_apply`, `on_accept` and `on_dismiss`, and
//!   the card then has no apply, enable, overwrite or dismiss control and no smart suggestions.
//! - **Untrusted text.** Everything ProtonDB sends goes through [`crate::text::one_line`] before
//!   it is drawn or named.
//! - **Ids.** Every element id and focus id starts with the prefix the card is built with
//!   (`<prefix>.tier`, `.stale`, `.state`, `.open`, `.refresh`, `.group.<n>.apply`,
//!   `.group.<n>.env.<m>.copy`, `.smart.env.<n>.accept`, `.smart.env.<n>.dismiss`, …). The outer
//!   element's id is the prefix, its debug selector `section:ProtonDB Guidance`; badges carry
//!   `pill:<text>`, banners `banner:<text>`, and code lines `code:<text>`.
//! - **Overwrite confirmation.** Applying a group whose variables conflict with the profile's
//!   does not draw anything inline: the owner opens an [`OverwriteDialog`] in a modal while
//!   [`ProtonDbGuidance::pending_overwrite`] is set.

mod groups;
mod overwrite;
#[cfg(test)]
mod overwrite_tests;
#[cfg(test)]
mod sanitize_tests;
mod suggestions;
#[cfg(test)]
mod tests;

pub use overwrite::{choice_suffix, OverwriteDialog, CANCEL, CONFIRM};

use std::rc::Rc;

use chrono::{DateTime, Utc};
use crosshook_view_model::launch::options::protondb::{
    banner as banner_for, format_tier_label, meta_items, stale_badge, state_label, tier_tone,
    Acceptance, MetaItem, ProtonDbGuidance, RecommendationGroup, TierTone, COMMUNITY_EMPTY,
    COMMUNITY_TITLE, SUBTITLE, TITLE,
};
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::focus::{FocusId, FocusLayer};
use crate::parts::{banner, button, observed, pill, status_line, text_line, CODE_LINE_MAX};
use crate::text::one_line;
use crate::theme::styles::{ButtonVariant, TextRole, Tone};
use crate::theme::{ColorToken, Theme};

/// Longest untrusted line drawn.
const LINE_MAX: usize = CODE_LINE_MAX;

type OnPlain = Rc<dyn Fn(&mut Window, &mut App)>;
type OnCopy = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
type OnApply = Rc<dyn Fn(&RecommendationGroup, &str, &mut Window, &mut App)>;
type OnAccept = Rc<dyn Fn(Acceptance, &mut Window, &mut App)>;
type OnDismiss = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The ProtonDB card. See the module docs for ids, selectors and lookup-only use.
pub struct ProtonDbCard<'a> {
    prefix: SharedString,
    state: &'a ProtonDbGuidance,
    now: DateTime<Utc>,
    trainer_version: Option<&'a str>,
    editable: bool,
    can_open: bool,
    on_refresh: Option<OnPlain>,
    on_open: Option<OnPlain>,
    on_copy: Option<OnCopy>,
    on_apply: Option<OnApply>,
    on_accept: Option<OnAccept>,
    on_dismiss: Option<OnDismiss>,
}

impl<'a> ProtonDbCard<'a> {
    /// The card for `state`, its ids starting with `prefix`; `now` dates the relative ages. It
    /// shows nothing ([`Self::build`] returns `None`) while the state has no Steam App ID.
    pub fn new(
        prefix: impl Into<SharedString>,
        state: &'a ProtonDbGuidance,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            prefix: prefix.into(),
            state,
            now,
            trainer_version: None,
            editable: false,
            can_open: false,
            on_refresh: None,
            on_open: None,
            on_copy: None,
            on_apply: None,
            on_accept: None,
            on_dismiss: None,
        }
    }

    /// The trainer version the summary lists.
    pub fn trainer_version(mut self, version: Option<&'a str>) -> Self {
        self.trainer_version = version;
        self
    }

    /// Whether the shown profile may be changed right now. While false, Apply, Enable and
    /// Overwrite are drawn dimmed and inert. Default: false.
    pub fn editable(mut self, editable: bool) -> Self {
        self.editable = editable;
        self
    }

    /// Whether Open in ProtonDB can open anything (a link backend and a source URL exist). The
    /// button is drawn only then and with [`Self::on_open`].
    pub fn can_open(mut self, can_open: bool) -> Self {
        self.can_open = can_open;
        self
    }

    /// "Refresh". Without it the button is not drawn.
    pub fn on_refresh(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_refresh = Some(Rc::new(f));
        self
    }

    /// "Open in ProtonDB".
    pub fn on_open(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }

    /// Copy of an item: called with its key (the label key of
    /// [`ProtonDbGuidance::copy_label`]) and its text. Without it no Copy button is drawn.
    pub fn on_copy(mut self, f: impl Fn(&str, &str, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    /// "Apply Suggested Env Vars" on a group: called with the group and its card key. Without it
    /// the button is not drawn.
    pub fn on_apply(
        mut self,
        f: impl Fn(&RecommendationGroup, &str, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_apply = Some(Rc::new(f));
        self
    }

    /// "Enable", "Apply" or "Overwrite" on a smart suggestion. Without it those buttons are not
    /// drawn.
    pub fn on_accept(mut self, f: impl Fn(Acceptance, &mut Window, &mut App) + 'static) -> Self {
        self.on_accept = Some(Rc::new(f));
        self
    }

    /// "Dismiss" on a smart suggestion: called with its entry id or variable name. Without it the
    /// button is not drawn.
    pub fn on_dismiss(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }

    fn id(&self, suffix: &str) -> SharedString {
        format!("{}.{suffix}", self.prefix).into()
    }

    fn focus_id(&self, suffix: &str) -> FocusId {
        FocusId::new(format!("{}.{suffix}", self.prefix))
    }

    /// Builds the card and registers its controls with `focus` for this frame; `None` while the
    /// state has no Steam App ID.
    pub fn build(
        self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if self.state.app_id().is_empty() {
            return None;
        }
        let theme = crate::form::theme(cx);
        let lookup = self.state.lookup();
        let mut body: Vec<AnyElement> = vec![self.header(&theme, cx)];
        if let Some(snapshot) = &lookup.snapshot {
            let items = meta_items(
                snapshot,
                lookup.cache.as_ref(),
                self.trainer_version,
                self.now,
            );
            body.push(summary(&theme, &items));
        }
        if let Some(shown) = banner_for(
            true,
            lookup.state,
            lookup.snapshot.is_some(),
            lookup.cache.as_ref(),
        ) {
            let tone = if shown.warns() {
                Tone::Warning
            } else {
                Tone::Info
            };
            body.push(banner(&theme, self.id("banner"), shown.text(), tone));
        }
        if let Some(row) = self.source_row(&theme, focus, window, cx) {
            body.push(row);
        }
        if let Some(snapshot) = &lookup.snapshot {
            body.push(text_line(&theme, TextRole::Heading, COMMUNITY_TITLE).into_any_element());
            if snapshot.groups.is_empty() {
                body.push(text_line(&theme, TextRole::Muted, COMMUNITY_EMPTY).into_any_element());
            }
            for (index, group) in snapshot.groups.iter().enumerate() {
                body.push(self.recommendation_group(group, index, &theme, focus, window, cx));
            }
        }
        if let Some(status) = self.state.status() {
            body.push(status_line(
                &theme,
                self.id("status"),
                &one_line(status, LINE_MAX),
                cx,
            ));
        }
        if lookup.snapshot.is_some() {
            body.extend(self.smart_suggestions(&theme, focus, window, cx));
        }
        Some(observed(
            div()
                .id(self.prefix.clone())
                .role(gpui::Role::Region)
                .aria_label(TITLE)
                .debug_selector(|| "section:ProtonDB Guidance".into())
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .p(theme.spacing(16.0))
                .rounded(theme.scaled(12.0))
                .border(theme.scaled(1.0))
                .border_color(theme.color(ColorToken::ProtondbAccentBorder))
                .bg(theme.color(ColorToken::ProtondbAccentBg08))
                .children(body),
        ))
    }

    /// The title, the subtitle, and the tier badge (or the lookup state) with the stale badge.
    fn header(&self, theme: &Theme, cx: &App) -> AnyElement {
        let lookup = self.state.lookup();
        let first = match &lookup.snapshot {
            Some(snapshot) => {
                let label = one_line(&format_tier_label(&snapshot.tier), 40);
                pill(
                    theme,
                    self.id("tier"),
                    &label,
                    tier_tone_of(tier_tone(&snapshot.tier)),
                    cx,
                )
            }
            None => pill(
                theme,
                self.id("state"),
                state_label(lookup.state),
                Tone::Neutral,
                cx,
            ),
        };
        let mut badges = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(theme.spacing(8.0))
            .child(first);
        if let Some(stale) = stale_badge(lookup, self.now) {
            badges = badges.child(pill(theme, self.id("stale"), &stale, Tone::Warning, cx));
        }
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap(theme.spacing(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(4.0))
                    .child(observed(
                        div()
                            .id(self.id("title"))
                            .role(gpui::Role::Heading)
                            .aria_label(TITLE)
                            .child(text_line(theme, TextRole::Heading, TITLE)),
                    ))
                    .child(text_line(theme, TextRole::Muted, SUBTITLE)),
            )
            .child(badges)
            .into_any_element()
    }

    /// "Open in ProtonDB ↗" and "Refresh"; `None` when neither can be drawn.
    fn source_row(
        &self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let mut row = div().flex().flex_wrap().gap(theme.spacing(8.0));
        let mut any = false;
        if let (true, Some(on_open)) = (self.can_open, self.on_open.clone()) {
            any = true;
            row = row.child(button(
                theme,
                self.focus_id("open"),
                "Open in ProtonDB ↗",
                ButtonVariant::Secondary,
                true,
                move |window, cx| on_open(window, cx),
                focus,
                window,
                cx,
            ));
        }
        if let Some(on_refresh) = self.on_refresh.clone() {
            any = true;
            let loading = self.state.is_loading();
            row = row.child(button(
                theme,
                self.focus_id("refresh"),
                if loading { "Refreshing…" } else { "Refresh" },
                ButtonVariant::Secondary,
                !loading,
                move |window, cx| on_refresh(window, cx),
                focus,
                window,
                cx,
            ));
        }
        any.then(|| row.into_any_element())
    }
}

/// The badge colour family of a tier.
fn tier_tone_of(tone: TierTone) -> Tone {
    match tone {
        TierTone::Platinum => Tone::Info,
        TierTone::Gold | TierTone::Bronze => Tone::Warning,
        TierTone::Native => Tone::Success,
        TierTone::Borked => Tone::Danger,
        TierTone::Silver | TierTone::Unknown => Tone::Neutral,
    }
}

/// The summary list (`<dl>`): one "Label: value" line per item.
fn summary(theme: &Theme, items: &[MetaItem]) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(12.0))
        .children(items.iter().map(|item| {
            text_line(
                theme,
                TextRole::Body,
                &format!("{}: {}", item.label, one_line(&item.value, 60)),
            )
            .into_any_element()
        }))
        .into_any_element()
}

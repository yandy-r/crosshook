//! Readiness nag banners (YAN-904, M3-12): the umu install guidance, the
//! Steam Deck caveats and the per-tool reminders, drawn from the shell's
//! [`NagBoard`](crate::screens::nag_board::NagBoard).
//!
//! [`stack`] returns one banner per active nag, in show order. Each is a
//! status region (an inset card with a leading icon, a heading, body lines
//! and an action row) and its controls are built in that order, so Tab (and
//! the D-pad and A, which the shell sends as the arrow keys and Enter)
//! reaches every banner before the page's own controls: Copy install
//! command, when the catalog has one, then Open documentation, when the
//! nag has a documentation link and the board a link backend, then
//! Dismiss, always a labelled button. Catalog text is untrusted: every line
//! goes through `one_line`. Nothing here has a timer, polls or calls the
//! app; Copy and Dismiss report to the board, which owns the dismissal and
//! its write, and Open documentation hands the link to
//! [`open_link`](crate::platform::links::open_link), which checks it
//! against the `crosshook-app` allow-list before the OpenURI portal sees it
//! and toasts a fixed, link-free error when it is refused or fails.

mod readiness;
mod steam_deck_caveats;
mod umu_install;

#[cfg(all(test, feature = "test-support"))]
mod docs_tests;
#[cfg(all(test, feature = "test-support"))]
mod tests;

use std::rc::Rc;

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::nags::{InstallGuidance, Nag, NagId, Surface};
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::ToastSpec;
use crosshook_widgets::text::{one_line, sanitize};
use crosshook_widgets::theme::styles::{
    self, ButtonSize, ButtonVariant, IconSize, SurfaceKind, TextRole,
};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::platform::clipboard::{Clipboard, SystemClipboard};
use crate::platform::links::open_link;
use crate::screens::nag_board::NagBoard;

/// Focus-id prefix of every nag banner and its controls.
pub const NAG_PREFIX: &str = "nag.";

/// The most characters of one line of catalog text a banner shows; an
/// install command is offered only up to this length, so what is copied is
/// what is shown.
const MAX_LINE: usize = crosshook_view_model::nags::MAX_GUIDANCE_LINE;
/// The most characters of a tool's display name in a title or a label.
const MAX_NAME: usize = 80;
/// The visible label of every Copy button.
const COPY_LABEL: &str = "Copy install command";
/// The visible label of every Open documentation button.
const DOCS_LABEL: &str = "Open documentation";
/// The visible label of every Dismiss button.
const DISMISS_LABEL: &str = "Dismiss";
/// The toast title once the install command is on the clipboard.
const COPIED: &str = "Install command copied";

/// The active nags of `surface` as banners in show order.
pub fn stack(
    board: &Entity<NagBoard>,
    surface: Surface,
    method: Option<LaunchMethod>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    board
        .read(cx)
        .registry()
        .nags_for(surface, method)
        .into_iter()
        .map(|nag| match nag {
            Nag::UmuInstall(guidance) => {
                umu_install::banner(board, &guidance, theme, focus, window, cx)
            }
            Nag::SteamDeckCaveats(caveats) => {
                steam_deck_caveats::banner(board, &caveats, theme, focus, window, cx)
            }
            Nag::Tool(tool) => readiness::banner(board, &tool, theme, focus, window, cx),
        })
        .collect()
}

/// What one banner shows.
struct Banner {
    /// The nag, which names the banner and its controls.
    id: NagId,
    /// The heading, and the status region's accessible name.
    title: String,
    /// The leading icon and its accent: a warning for a required tool that
    /// is missing, an info accent for everything else.
    icon: (Icon, ColorToken),
    /// The body lines under the heading.
    body: Vec<AnyElement>,
    /// The action row: Copy install command, Open documentation, then Dismiss.
    actions: Vec<AnyElement>,
}

/// The key a nag's banner and controls are named after: the key its
/// dismissal is persisted under. A nag the registry lists for a surface
/// always has one; the session-only gamescope notice is no nag of a surface.
fn key_of(id: &NagId) -> &str {
    id.key()
        .expect("a nag of a surface is persisted when dismissed")
}

/// The focus id of a banner control: `nag.<key>.<control>`.
fn control_id(id: &NagId, control: &str) -> String {
    format!("{NAG_PREFIX}{}.{control}", key_of(id))
}

/// One banner: a status region named after its heading, with the leading
/// icon, the body lines and the action row. `actions` hold the controls the
/// caller built first, in Tab order.
fn frame(theme: &Theme, banner: Banner) -> AnyElement {
    let Banner {
        id,
        title,
        icon,
        body,
        actions,
    } = banner;
    let text = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .flex_1()
        .min_w_0()
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title.clone()),
        )
        .children(body)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(actions),
        );
    let banner = styles::surface(theme, SurfaceKind::Inset)
        .apply(div())
        .id(format!("{NAG_PREFIX}{}", key_of(&id)))
        .role(gpui::Role::Status)
        .aria_label(title)
        .flex()
        .items_start()
        .gap(theme.spacing(12.0))
        .child(styles::icon(theme, icon.0, IconSize::Md, icon.1))
        .child(text);
    observed(banner)
}

/// Makes a status region observable by headless tests, so its role and
/// accessible name can be queried.
fn observed(region: gpui::Stateful<gpui::Div>) -> AnyElement {
    #[cfg(any(test, feature = "test-support"))]
    let region = {
        use gpui_kit::TestSupportExt as _;
        region.test_support()
    };
    region.into_any_element()
}

/// One line of untrusted catalog text: flattened to one line and bounded.
fn line(theme: &Theme, role: TextRole, raw: &str) -> AnyElement {
    flat_line(theme, role, one_line(raw, MAX_LINE))
}

/// One line of text already made single-line and bounded.
fn flat_line(theme: &Theme, role: TextRole, flat: String) -> AnyElement {
    styles::text(theme, role)
        .apply(div())
        .child(flat)
        .into_any_element()
}

/// The body of install guidance: what to install, the command to run on the
/// host and the documentation link.
fn guidance(theme: &Theme, guidance: &InstallGuidance) -> Vec<AnyElement> {
    let mut body = vec![line(theme, TextRole::Body, &guidance.description)];
    body.extend(
        guidance
            .install_command
            .as_deref()
            .map(|command| line(theme, TextRole::Mono, command)),
    );
    body.extend(
        guidance
            .docs_url
            .as_deref()
            .map(|url| line(theme, TextRole::Muted, url)),
    );
    body
}

/// A compact button of the action row, in the content zone's Tab order.
fn action(
    id: String,
    label: String,
    variant: ButtonVariant,
    text: &'static str,
    theme: &Theme,
) -> Focusable {
    let face = styles::button(theme, variant, ButtonSize::Compact)
        .apply(div().id("button-face"), true)
        .flex()
        .items_center()
        .child(text);
    Focusable::new(id, Zone::Content, A11y::new(Role::Button, label), face)
}

/// The Dismiss button of the nag: `nag.<key>.dismiss`, always a labelled
/// button (never an icon-only close), reporting the dismissal to the board.
fn dismiss(
    board: &Entity<NagBoard>,
    id: &NagId,
    label: String,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let me = board.clone();
    let nag = id.clone();
    action(
        control_id(id, "dismiss"),
        label,
        ButtonVariant::Ghost,
        DISMISS_LABEL,
        theme,
    )
    .on_activate(move |_, cx| me.update(cx, |board, cx| board.dismiss(nag.clone(), cx)))
    .build(focus, window, cx)
}

/// The Copy install command button of the nag: `nag.<key>.copy`. Puts the
/// command on the clipboard and toasts that it was copied; the banner stays.
fn copy(
    board: &Entity<NagBoard>,
    id: &NagId,
    command: &str,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let me = board.clone();
    let clipboard: Rc<dyn Clipboard> = Rc::new(SystemClipboard);
    let command = command.to_owned();
    action(
        control_id(id, "copy"),
        COPY_LABEL.to_owned(),
        ButtonVariant::Secondary,
        COPY_LABEL,
        theme,
    )
    .on_activate(move |_, cx| {
        clipboard.write_text(&command, cx);
        let overlays = me.read(cx).overlays().clone();
        overlays.toast(ToastSpec::info(COPIED), cx);
    })
    .build(focus, window, cx)
}

/// The Open documentation button of the nag: `nag.<key>.docs`, labelled
/// `label` for assistive tech. Opens `url` (an `https://` link the bridge
/// kept) through the board's link backend: the allow-list check, then the
/// OpenURI portal; a refused or failed link raises a fixed error toast and
/// the banner stays. `None` when the board has no link backend, so no
/// button is drawn that could not act.
#[allow(clippy::too_many_arguments)] // The banner's drawing context travels together.
fn docs(
    board: &Entity<NagBoard>,
    id: &NagId,
    url: &str,
    label: String,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let links = board.read(cx).links()?.clone();
    let overlays = board.read(cx).overlays().clone();
    let url = url.to_owned();
    Some(
        action(
            control_id(id, "docs"),
            label,
            ButtonVariant::Secondary,
            DOCS_LABEL,
            theme,
        )
        .on_activate(move |_, cx| open_link(links.clone(), &overlays, url.clone(), cx).detach())
        .build(focus, window, cx),
    )
}

/// The tool's display name, flattened and bounded, for titles and labels.
fn display_name(raw: &str) -> String {
    sanitize(raw, MAX_NAME, "host tool")
}

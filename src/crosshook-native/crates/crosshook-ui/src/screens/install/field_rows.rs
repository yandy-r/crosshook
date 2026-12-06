//! Generic field rows for the Install and Update forms: a text or path input
//! with its Browse button, and the Proton discovery row (the detected-install
//! select, "Detect again", and the path field). Callers pass the field's
//! texts and the intents to send, so both forms share them; the Run tab keeps
//! its own rows in `fields`.

use std::rc::Rc;

use crosshook_view_model::profile::editor::{PickerSpec, ProtonInstallOption, ProtonInstalls};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{
    Field, FieldStatus, Select, SelectOption, SelectState, TextInput, TextInputState,
};
use crosshook_widgets::r#virtual::{LogView, LogViewState};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Context, ElementId, Entity,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Window,
};

use super::InstallScreen;

/// What a text or path row shows. It owns what it needs from the screen, so
/// building the row can take the context mutably.
pub(super) struct Row {
    /// The input's focus id.
    pub id: String,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub help: &'static str,
    pub value: String,
    pub error: Option<String>,
    pub editable: bool,
    /// The chooser a Browse button opens; `None` draws no button.
    pub picker: Option<PickerSpec>,
    pub input: Entity<TextInputState>,
}

/// A labelled input with an optional Browse button. `on_change` receives the
/// typed text; `on_browse` runs when Browse is activated.
pub(super) fn text_row(
    screen: &Entity<InstallScreen>,
    row: Row,
    on_change: impl Fn(&mut InstallScreen, String, &mut Context<InstallScreen>) + 'static,
    on_browse: impl Fn(&mut InstallScreen, &mut Context<InstallScreen>) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let Row {
        id,
        label,
        placeholder,
        help,
        value,
        error,
        editable,
        picker,
        input,
    } = row;
    let invalid = error.is_some();
    let weak = screen.downgrade();
    let input = TextInput::new(id.clone(), &input, value)
        .label(label)
        .placeholder(placeholder)
        .disabled(!editable)
        .invalid(invalid)
        .on_change(move |value, _, cx| {
            weak.update(cx, |screen, cx| on_change(screen, value, cx))
                .ok();
        })
        .build(focus, window, cx);
    let mut elements = vec![div().flex_1().child(input).into_any_element()];
    if picker.is_some() {
        let weak = screen.downgrade();
        let face = styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
            .apply(div().id("button-face"), editable)
            .flex()
            .items_center()
            .justify_center()
            .when(!editable, |face| face.opacity(0.5))
            .child(format!("Browse for {label}"));
        let browse = Focusable::new(
            format!("{id}.browse"),
            Zone::Content,
            A11y::new(Role::Button, format!("Browse for {label}")),
            face,
        )
        .disabled(!editable)
        .on_activate(move |_, cx| {
            weak.update(cx, |screen, cx| on_browse(screen, cx)).ok();
        })
        .build(focus, window, cx);
        elements.push(browse);
    }
    Field::new(id, label)
        .help(help)
        .status(FieldStatus {
            error: error.map(SharedString::from),
            dirty: false,
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .children(elements),
        )
        .into_any_element()
}

/// What the Proton discovery row shows (owned copies of the discovery state).
pub(super) struct ProtonRow {
    /// The focus id of the select: `<prefix>.installs`; the path field is
    /// drawn by the caller.
    pub id_prefix: &'static str,
    pub editable: bool,
    pub installs: Vec<ProtonInstallOption>,
    pub labels: Vec<String>,
    /// The install matching the form's Proton path, if any.
    pub selected: Option<usize>,
    pub loading: bool,
    /// The last discovery's error, if it failed.
    pub error: Option<String>,
}

impl ProtonRow {
    /// The row for the state `proton` and the form's `proton_path`.
    pub fn new(
        id_prefix: &'static str,
        editable: bool,
        proton: &ProtonInstalls,
        proton_path: &str,
    ) -> Self {
        let (installs, labels, loading): (&[ProtonInstallOption], &[String], bool) = match proton {
            ProtonInstalls::Loaded(installs, labels) => (installs, labels, false),
            ProtonInstalls::Loading(installs, labels) => (installs, labels, true),
            ProtonInstalls::Idle | ProtonInstalls::Failed(_) => (&[], &[], false),
        };
        let current = proton_path.trim();
        let selected = installs
            .iter()
            .position(|install| install.path.trim() == current);
        Self {
            id_prefix,
            editable,
            installs: installs.to_vec(),
            labels: labels.to_vec(),
            selected,
            loading,
            error: match proton {
                ProtonInstalls::Failed(message) => Some(message.clone()),
                _ => None,
            },
        }
    }
}

/// The detected-Proton select and "Detect again". `on_pick` receives the
/// chosen install's path; `on_reload` asks for discovery again.
pub(super) fn proton_row(
    screen: &Entity<InstallScreen>,
    row: ProtonRow,
    select_state: &Entity<SelectState>,
    on_pick: impl Fn(&mut InstallScreen, String, &mut Context<InstallScreen>) + 'static,
    on_reload: impl Fn(&mut InstallScreen, &mut Context<InstallScreen>) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let options: Vec<SelectOption<String>> = row
        .installs
        .iter()
        .zip(row.labels)
        .map(|(install, label)| SelectOption::new(install.path.clone(), label.clone()))
        .collect();
    let selected = row.selected.map(|index| row.installs[index].path.clone());
    let weak = screen.downgrade();
    let select = Select::new(
        format!("{}.installs", row.id_prefix),
        select_state,
        options,
        selected.as_ref(),
    )
    .label("Detected Proton install")
    .placeholder(if row.loading {
        "Detecting Proton installs…"
    } else {
        "Detected Proton install"
    })
    .disabled(!row.editable)
    .on_change(move |path: &String, _, cx| {
        weak.update(cx, |screen, cx| on_pick(screen, path.clone(), cx))
            .ok();
    })
    .build(focus, window, cx);
    let weak = screen.downgrade();
    let enabled = row.editable && !row.loading;
    let face = styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div().id("button-face"), enabled)
        .flex()
        .items_center()
        .justify_center()
        .when(!enabled, |face| face.opacity(0.5))
        .child("Detect again");
    let reload = Focusable::new(
        format!("{}.reload", row.id_prefix),
        Zone::Content,
        A11y::new(Role::Button, "Detect again"),
        face,
    )
    .disabled(!enabled)
    .on_activate(move |_, cx| {
        weak.update(cx, |screen, cx| on_reload(screen, cx)).ok();
    })
    .build(focus, window, cx);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(div().flex_1().child(select))
                .child(reload),
        )
        .children(row.error.map(|message| {
            Region::Alert.named(
                styles::text(&theme, TextRole::Body)
                    .apply(div().id(format!("{}.error", row.id_prefix)))
                    .text_color(theme.color(ColorToken::Danger))
                    .child(message.clone()),
                message,
                cx,
            )
        }))
        .into_any_element()
}

/// A page action button (the Run page has its own, bound to `RunIntent`).
/// `description` is the accessible description of a destructive action.
pub(super) fn action_button(
    screen: &Entity<InstallScreen>,
    id: String,
    label: String,
    variant: ButtonVariant,
    enabled: bool,
    description: Option<&'static str>,
    on_activate: impl Fn(&mut InstallScreen, &mut Context<InstallScreen>) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let face = styles::button(&theme, variant, ButtonSize::Regular)
        .apply(div().id("button-face"), enabled)
        .flex()
        .items_center()
        .justify_center()
        .when(!enabled, |face| face.opacity(0.5))
        .child(label.clone());
    let weak = screen.downgrade();
    let a11y = A11y::new(Role::Button, label);
    let a11y = match description {
        Some(text) => a11y.description(text),
        None => a11y,
    };
    Focusable::new(id, Zone::Content, a11y, face)
        .disabled(!enabled)
        .on_activate(move |_, cx| {
            weak.update(cx, |screen, cx| on_activate(screen, cx)).ok();
        })
        .build(focus, window, cx)
}

/// What the status card shows under a form (owned copies, so building it can
/// take the context mutably).
pub(super) struct Status {
    /// The stage badge (left) and whether it is a failure (danger colour).
    pub stage: (&'static str, bool),
    /// The pills at the right of the status row.
    pub pills: Vec<String>,
    pub status: String,
    pub hint: String,
    /// The error banner and the general validation error.
    pub errors: Vec<String>,
    /// Label / value rows (log path, resolved prefix).
    pub rows: Vec<(&'static str, String)>,
    /// The output region: its focus id, title, a snapshot of the view,
    /// whether output arrived, and the clipboard for the copy actions.
    pub log: Option<(
        &'static str,
        &'static str,
        LogViewState,
        bool,
        Rc<dyn crate::platform::clipboard::Clipboard>,
    )>,
    /// A warning shown while a run can be cancelled.
    pub cancel_warning: Option<&'static str>,
}

/// The status card (Classic `InstallReviewSummary` / the update panel's
/// status): stage, status and hint, errors, path rows, the output region and
/// the cancel warning.
pub(super) fn status_card(
    theme: &Theme,
    status: Status,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut body = div().flex().flex_col().gap(theme.spacing(10.0));
    let mut header = div()
        .flex()
        .items_start()
        .justify_between()
        .gap(theme.spacing(12.0))
        .child(
            div().flex().flex_col().gap(theme.spacing(4.0)).child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child(status.stage.0),
            ),
        );
    if !status.pills.is_empty() {
        header = header.child(div().flex().flex_wrap().gap(theme.spacing(8.0)).children(
            status.pills.into_iter().map(|pill| {
                styles::tone(theme, styles::Tone::Neutral)
                    .apply(styles::text(theme, TextRole::Caption).apply(div()))
                    .border(theme.scaled(1.0))
                    .rounded(theme.length(LengthToken::RadiusMd))
                    .px(theme.spacing(8.0))
                    .py(theme.spacing(2.0))
                    .child(pill)
            }),
        ));
    }
    body = body.child(header);
    if !status.status.is_empty() {
        let message = status.status;
        body = body.child(
            Region::Status.named(
                styles::text(theme, TextRole::Body)
                    .apply(div().id("install.status"))
                    .child(message.clone()),
                message,
                cx,
            ),
        );
    }
    for (index, message) in status.errors.iter().enumerate() {
        body = body.child(
            Region::Alert.named(
                styles::text(theme, TextRole::Body)
                    .apply(div().id(ElementId::Name(
                        format!("install.status-error.{index}").into(),
                    )))
                    .text_color(theme.color(ColorToken::Danger))
                    .child(message.clone()),
                message.clone(),
                cx,
            ),
        );
    }
    if !status.hint.is_empty() {
        body = body.child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(status.hint),
        );
    }
    for (label, value) in status.rows {
        if value.is_empty() {
            continue;
        }
        body = body.child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(12.0))
                .child(
                    styles::text(theme, TextRole::Caption)
                        .apply(div())
                        .min_w(theme.spacing(150.0))
                        .child(label),
                )
                .child(
                    styles::text(theme, TextRole::Mono)
                        .apply(div())
                        .child(crosshook_widgets::text::one_line(&value, 300)),
                ),
        );
    }
    if let Some((log_id, title, log, has_output, clipboard)) = status.log {
        let mut output = div().flex().flex_col().gap(theme.spacing(6.0)).child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title),
        );
        if !has_output {
            output = output.child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .child("Waiting for output..."),
            );
        }
        let clipboard = clipboard.clone();
        output = output.child(
            div().h(theme.spacing(320.0)).child(
                LogView::new(log_id, title, &log)
                    .on_copy(move |text, _, cx| clipboard.write_text(&text, cx))
                    .build(focus, window, cx),
            ),
        );
        body = body.child(output);
    }
    if let Some(warning) = status.cancel_warning {
        body = body.child(
            Region::Status.named(
                styles::text(theme, TextRole::Muted)
                    .apply(div().id("install.status-cancel-warning"))
                    .child(warning),
                warning,
                cx,
            ),
        );
    }
    styles::surface(theme, styles::SurfaceKind::Inset)
        .apply(div())
        .p(theme.spacing(16.0))
        .child(body)
        .into_any_element()
}

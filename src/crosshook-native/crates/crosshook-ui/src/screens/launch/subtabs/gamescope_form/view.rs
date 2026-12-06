//! Draws a [`GamescopeForm`]: the enable checkbox (with the trainer's hint),
//! the capability banner, the session warning, the derived-config notice,
//! then the settings: Resolution, Performance, Display Flags, HDR and
//! Advanced. The body is dimmed and inert unless `body_editable`.
//!
//! Parity oracle: React `GamescopeConfigPanel.tsx`. The settings and
//! Advanced are collapsible sections, as in Classic; the owner keeps whether
//! they are open ([`super::GamescopeFormState::sections`]).

use std::rc::Rc;

use crosshook_view_model::launch::options::gamescope::{self as gs, GamescopeNumber};
use crosshook_view_model::launch::options::{
    GamescopeEdit, GamescopeFilter, GamescopeFlag, GamescopeText, ResolutionTarget,
};
use crosshook_widgets::collapsible::CollapsibleSection;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Checkbox, Field, FieldStatus, Select, SelectOption, TextInput};
use crosshook_widgets::theme::styles::{TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, ElementId, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, Styled as _, Window,
};

use super::{GamescopeForm, GamescopeSection};
use crate::screens::launch::subtabs::capability;
use crate::screens::launch::subtabs::section::{alert_banner, banner, text_line};

type OnEdit = Rc<dyn Fn(GamescopeEdit, &mut App)>;

/// One frame's context for the field builders.
struct Ctx<'a> {
    form: &'a GamescopeForm,
    theme: &'a Theme,
    disabled: bool,
}

impl Ctx<'_> {
    fn id(&self, suffix: &str) -> String {
        format!("{}.{suffix}", self.form.prefix)
    }

    fn on_edit(&self) -> OnEdit {
        self.form.on_edit.clone()
    }

    fn section(&self, title: &str, children: Vec<AnyElement>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(self.theme.spacing(10.0))
            .child(text_line(self.theme, TextRole::Eyebrow, title))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(self.theme.spacing(16.0))
                    .children(children),
            )
            .into_any_element()
    }

    fn column(&self, child: impl IntoElement) -> AnyElement {
        div()
            .flex_1()
            .min_w(self.theme.scaled(200.0))
            .child(child)
            .into_any_element()
    }

    fn note(&self, id: String, text: &str, tone: Tone) -> AnyElement {
        banner(self.theme, ElementId::Name(id.into()), text, tone)
    }

    /// A collapsible `section` titled `title`, open per the owner; the
    /// caller adds its body.
    fn collapsible<'a>(
        &self,
        section: GamescopeSection,
        title: &'static str,
        open: bool,
    ) -> CollapsibleSection<'a> {
        let on_section = self.form.on_section.clone();
        CollapsibleSection::new(self.id(section_id(section)), title)
            .expanded(open)
            .on_toggle(move |next, _, cx| on_section(section, next, cx))
    }
}

/// The header's focus id suffix for `section`.
fn section_id(section: GamescopeSection) -> &'static str {
    match section {
        GamescopeSection::Settings => "settings",
        GamescopeSection::Advanced => "advanced",
    }
}

impl GamescopeForm {
    /// Draws the form and registers its controls with `focus`.
    pub fn build(
        self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let ctx = Ctx {
            form: &self,
            theme,
            disabled: !self.body_editable,
        };
        let mut form = div().flex().flex_col().gap(theme.spacing(16.0));
        form = form.child(enable(&ctx, focus, window, cx));
        if let Some(gate) = capability::banner(
            theme,
            &self.prefix,
            &self.gate,
            self.on_copy_install.clone(),
            self.on_open_docs.clone(),
            focus,
            window,
            cx,
        ) {
            form = form.child(gate);
        }
        if let Some(warning) = self.record.session_warning(self.inside_session) {
            // Classic's `role="alert"`.
            form = form.child(alert_banner(
                theme,
                ElementId::Name(ctx.id("session").into()),
                warning,
                Tone::Warning,
                cx,
            ));
        }
        if let Some(notice) = &self.derived_notice {
            form = form.child(ctx.note(ctx.id("derived"), notice, Tone::Info));
        }
        form.child(settings(&ctx, focus, window, cx))
            .into_any_element()
    }
}

fn enable(ctx: &Ctx<'_>, focus: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
    let on_edit = ctx.on_edit();
    let mut checkbox = Checkbox::new(ctx.id("enabled"), gs::ENABLE_LABEL)
        .checked(ctx.form.record.enabled)
        .on_change(move |next, _, cx| on_edit(GamescopeEdit::Enabled(next), cx));
    if let Some(hint) = &ctx.form.enable_hint {
        checkbox = checkbox.description(hint.clone());
    }
    let checkbox = checkbox.build(focus, window, cx);
    match &ctx.form.enable_hint {
        Some(hint) => div()
            .flex()
            .flex_col()
            .gap(ctx.theme.spacing(4.0))
            .child(checkbox)
            .child(text_line(ctx.theme, TextRole::Muted, hint))
            .into_any_element(),
        None => checkbox,
    }
}

/// Classic's "Gamescope Settings" collapsible.
fn settings(
    ctx: &Ctx<'_>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    ctx.collapsible(
        GamescopeSection::Settings,
        gs::SETTINGS_SECTION,
        ctx.form.sections.settings,
    )
    .body(|focus, window, cx| settings_body(ctx, focus, window, cx))
    .build(focus, window, cx)
}

/// The settings: dimmed and inert unless the body takes edits.
fn settings_body(
    ctx: &Ctx<'_>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let disabled = ctx.disabled;
    let selector = ctx.id(if disabled {
        "body.disabled"
    } else {
        "body.enabled"
    });
    let resolution = ResolutionTarget::ALL
        .into_iter()
        .map(|target| ctx.column(resolution(ctx, target, focus, window, cx)))
        .collect();
    let performance = vec![
        ctx.column(number(
            ctx,
            GamescopeNumber::FrameRateLimit,
            None,
            focus,
            window,
            cx,
        )),
        ctx.column(filter(ctx, focus, window, cx)),
        ctx.column(sharpness(ctx, focus, window, cx)),
    ];
    let display = GamescopeFlag::DISPLAY
        .into_iter()
        .map(|flag| flag_box(ctx, flag, focus, window, cx))
        .collect();
    let hdr = vec![flag_box(ctx, GamescopeFlag::Hdr, focus, window, cx)];
    div()
        .flex()
        .flex_col()
        .gap(ctx.theme.spacing(20.0))
        .debug_selector(move || selector.clone())
        .when(disabled, |body| body.opacity(0.4))
        .child(ctx.section(gs::RESOLUTION_SECTION, resolution))
        .child(ctx.section(gs::PERFORMANCE_SECTION, performance))
        .child(ctx.section(gs::DISPLAY_FLAGS_SECTION, display))
        .child(ctx.section(gs::HDR_SECTION, hdr))
        .child(advanced(ctx, focus, window, cx))
        .into_any_element()
}

fn resolution(
    ctx: &Ctx<'_>,
    target: ResolutionTarget,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let value = ctx
        .form
        .record
        .resolution_preset(target)
        .map_or_else(String::new, |preset| preset.value.to_owned());
    let options = std::iter::once(SelectOption::new(String::new(), gs::CUSTOM))
        .chain(
            gs::RESOLUTION_PRESETS
                .iter()
                .map(|preset| SelectOption::new(preset.value.to_owned(), preset.label)),
        )
        .collect();
    let on_edit = ctx.on_edit();
    let id = ctx.id(target.id());
    let select = Select::new(
        format!("{id}.preset"),
        ctx.form.controls.preset(target),
        options,
        Some(&value),
    )
    .label(target.label())
    .placeholder(gs::CUSTOM)
    .disabled(ctx.disabled)
    .on_change(move |value: &String, _, cx| {
        on_edit(GamescopeEdit::ResolutionPreset(target, value.clone()), cx);
    })
    .build(focus, window, cx);
    let (width, width_error) = input(ctx, target.width(), focus, window, cx);
    let (height, height_error) = input(ctx, target.height(), focus, window, cx);
    let size = div()
        .flex()
        .items_center()
        .gap(ctx.theme.spacing(8.0))
        .child(div().flex_1().child(width))
        .child(text_line(ctx.theme, TextRole::Muted, gs::TIMES))
        .child(div().flex_1().child(height));
    Field::new(id, target.label())
        .help(target.help())
        .status(status(width_error.or(height_error)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(ctx.theme.spacing(8.0))
                .child(select)
                .child(size),
        )
        .into_any_element()
}

fn status(error: Option<&'static str>) -> FieldStatus {
    FieldStatus {
        error: error.map(SharedString::from),
        dirty: false,
    }
}

/// A text input for `field` and its error; inert while `disabled` or the body is.
fn text_input(
    ctx: &Ctx<'_>,
    field: GamescopeText,
    label: &str,
    placeholder: &str,
    disabled: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, Option<&'static str>) {
    let (text, error) = ctx.form.texts.get(field);
    let on_edit = ctx.on_edit();
    let element = TextInput::new(ctx.id(field.id()), ctx.form.controls.input(field), text)
        .label(label.to_owned())
        .placeholder(placeholder.to_owned())
        .disabled(ctx.disabled || disabled)
        .invalid(error.is_some())
        .on_change(move |value: String, _: &mut Window, cx: &mut App| {
            on_edit(GamescopeEdit::Text(field, value), cx);
        })
        .build(focus, window, cx);
    (element, error)
}

fn input(
    ctx: &Ctx<'_>,
    field: GamescopeNumber,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, Option<&'static str>) {
    let disabled = field == GamescopeNumber::FsrSharpness && !ctx.form.record.is_fsr();
    text_input(
        ctx,
        GamescopeText::Number(field),
        field.label(),
        field.placeholder(),
        disabled,
        focus,
        window,
        cx,
    )
}

/// A number field under its own label, with `help` when given.
fn number(
    ctx: &Ctx<'_>,
    field: GamescopeNumber,
    help: Option<&str>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (element, error) = input(ctx, field, focus, window, cx);
    let label = if field == GamescopeNumber::FsrSharpness && !ctx.form.record.is_fsr() {
        format!("{} {}", field.label(), gs::SHARPNESS_FSR_ONLY)
    } else {
        field.label().to_owned()
    };
    let mut wrapped = Field::new(ctx.id(field.id()), label)
        .status(status(error))
        .child(element);
    if let Some(help) = help {
        wrapped = wrapped.help(help.to_owned());
    }
    wrapped.into_any_element()
}

fn filter(ctx: &Ctx<'_>, focus: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
    let options = std::iter::once(SelectOption::new(None, gs::FILTER_NONE))
        .chain(
            GamescopeFilter::ALL
                .into_iter()
                .map(|filter| SelectOption::new(Some(filter), filter.label())),
        )
        .collect();
    let on_edit = ctx.on_edit();
    let id = ctx.id("upscale_filter");
    let select = Select::new(
        id.clone(),
        &ctx.form.controls.filter,
        options,
        Some(&ctx.form.record.upscale_filter),
    )
    .label(gs::FILTER_LABEL)
    .placeholder(gs::FILTER_NONE)
    .disabled(ctx.disabled)
    .on_change(move |value: &Option<GamescopeFilter>, _, cx| {
        on_edit(GamescopeEdit::Filter(*value), cx);
    })
    .build(focus, window, cx);
    Field::new(id, gs::FILTER_LABEL)
        .child(select)
        .into_any_element()
}

/// The sharpness field, dimmed with "(FSR filter only)" unless the filter is FSR.
fn sharpness(
    ctx: &Ctx<'_>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let fsr = ctx.form.record.is_fsr();
    div()
        .when(!fsr, |field| field.opacity(0.5))
        .child(number(
            ctx,
            GamescopeNumber::FsrSharpness,
            Some(gs::SHARPNESS_HELP),
            focus,
            window,
            cx,
        ))
        .into_any_element()
}

fn flag_box(
    ctx: &Ctx<'_>,
    flag: GamescopeFlag,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let on_edit = ctx.on_edit();
    let mut checkbox = Checkbox::new(ctx.id(flag.id()), flag.label())
        .checked(ctx.form.record.flag(flag))
        .disabled(ctx.disabled)
        .on_change(move |next, _, cx| on_edit(GamescopeEdit::Flag(flag, next), cx));
    if let Some(hint) = flag.hint() {
        checkbox = checkbox.hint(hint);
    }
    checkbox.build(focus, window, cx)
}

/// Classic's "Advanced" collapsible: allow nested and extra arguments.
fn advanced(
    ctx: &Ctx<'_>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    ctx.collapsible(
        GamescopeSection::Advanced,
        gs::ADVANCED_SECTION,
        ctx.form.sections.advanced,
    )
    .body(|focus, window, cx| advanced_body(ctx, focus, window, cx))
    .build(focus, window, cx)
}

fn advanced_body(
    ctx: &Ctx<'_>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let nested = div()
        .flex()
        .flex_col()
        .gap(ctx.theme.spacing(6.0))
        .child(flag_box(ctx, GamescopeFlag::AllowNested, focus, window, cx))
        .child(text_line(ctx.theme, TextRole::Muted, gs::NESTED_HELP));
    let (args, _) = text_input(
        ctx,
        GamescopeText::ExtraArgs,
        gs::EXTRA_ARGS_LABEL,
        gs::EXTRA_ARGS_PLACEHOLDER,
        false,
        focus,
        window,
        cx,
    );
    let args = Field::new(ctx.id(GamescopeText::ExtraArgs.id()), gs::EXTRA_ARGS_LABEL)
        .help(gs::EXTRA_ARGS_HELP)
        .child(args);
    div()
        .flex()
        .flex_col()
        .gap(ctx.theme.spacing(14.0))
        .child(nested)
        .child(args)
        .into_any_element()
}

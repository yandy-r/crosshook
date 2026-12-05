//! The form gallery (debug feature `gallery`): every form primitive on one page, bound to a
//! [`Form`] the way a screen binds them. `cargo run -p crosshook-widgets --example form_gallery
//! --features gallery` opens it; the form tests drive it for the validation and focus-traversal
//! acceptance tests and the layout snapshot.

use crosshook_view_model::{Form, FormModel, Secret, SubmitId};
use gpui::{
    div, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window,
};

use super::{
    row_errors, AutosaveChip, AutosaveStatus, Combobox, ComboboxState, Field, FieldStatus,
    KeyValueRow, KeyValueTable, KeyValueTableState, NumberInput, NumberInputState, NumberSpec,
    SecretInput, SecretInputState, Select, SelectOption, SelectState, Tab, TabStrip,
};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::theme::styles::{self, ButtonSize, ButtonVariant};

/// How the demo game launches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Steam,
    Proton,
    Native,
}

/// The demo form's value: one field per primitive.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LaunchSettings {
    pub method: Option<Method>,
    pub proton: Option<SharedString>,
    pub fps_limit: f64,
    pub env: Vec<KeyValueRow>,
    pub api_key: Secret,
}

/// The fields of [`LaunchSettings`], in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LaunchField {
    Method,
    Proton,
    FpsLimit,
    Env,
    ApiKey,
}

impl FormModel for LaunchSettings {
    type Field = LaunchField;
    const FIELDS: &'static [LaunchField] = &[
        LaunchField::Method,
        LaunchField::Proton,
        LaunchField::FpsLimit,
        LaunchField::Env,
        LaunchField::ApiKey,
    ];

    fn field_id(field: LaunchField) -> &'static str {
        match field {
            LaunchField::Method => "launch_method",
            LaunchField::Proton => "proton_path",
            LaunchField::FpsLimit => "fps_limit",
            LaunchField::Env => "env_vars",
            LaunchField::ApiKey => "steamgriddb_api_key",
        }
    }

    fn field_changed(&self, other: &Self, field: LaunchField) -> bool {
        match field {
            LaunchField::Method => self.method != other.method,
            LaunchField::Proton => self.proton != other.proton,
            LaunchField::FpsLimit => self.fps_limit != other.fps_limit,
            LaunchField::Env => self.env != other.env,
            LaunchField::ApiKey => self.api_key != other.api_key,
        }
    }

    fn validate(&self) -> Vec<(LaunchField, &'static str)> {
        let mut errors = Vec::new();
        if self.method.is_none() {
            errors.push((LaunchField::Method, "Choose a launch method"));
        }
        if row_errors(&self.env).iter().any(Option::is_some) {
            errors.push((LaunchField::Env, "Fix the highlighted variables"));
        }
        errors
    }
}

/// The gallery's sections, switched by its [`TabStrip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Launch,
    Artwork,
    Advanced,
}

/// The gallery's root view.
pub struct FormGallery {
    pub focus: FocusLayer,
    pub form: Form<LaunchSettings>,
    pub section: Section,
    /// The submit attempt in flight, finished by the caller (the gallery has no backend).
    pub pending: Option<SubmitId>,
    method: Entity<SelectState>,
    proton: Entity<ComboboxState>,
    fps: Entity<NumberInputState>,
    env: Entity<KeyValueTableState>,
    api_key: Entity<SecretInputState>,
}

impl FormGallery {
    /// Builds the gallery with a pristine form. Call [`crate::focus::bind_keys`] and
    /// [`super::bind_keys`] once per app before opening it.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus: FocusLayer::new("form-gallery", cx),
            form: Form::new(LaunchSettings {
                fps_limit: 60.0,
                ..LaunchSettings::default()
            }),
            section: Section::Launch,
            pending: None,
            method: cx.new(|_| SelectState::new()),
            proton: cx.new(|cx| ComboboxState::new(window, cx)),
            fps: cx.new(|cx| NumberInputState::new(window, cx)),
            env: cx.new(|cx| KeyValueTableState::new(window, cx)),
            api_key: cx.new(|cx| SecretInputState::new(window, cx)),
        }
    }

    fn edit(
        cx: &mut gpui::App,
        view: &gpui::WeakEntity<Self>,
        field: LaunchField,
        f: impl FnOnce(&mut LaunchSettings),
    ) {
        view.update(cx, |gallery, cx| {
            gallery.form.edit(field, f);
            cx.notify();
        })
        .ok();
    }

    fn field(&self, id: &'static str, label: &'static str, field: LaunchField) -> Field {
        Field::new(id, label).status(FieldStatus::of(&self.form, field))
    }

    fn controls(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = cx.weak_entity();
        let value = self.form.value().clone();
        let status = |field| FieldStatus::of(&self.form, field);
        let (v1, v2, v3, v4, v5) = (
            view.clone(),
            view.clone(),
            view.clone(),
            view.clone(),
            view.clone(),
        );
        let method = Select::new(
            "method",
            &self.method,
            vec![
                SelectOption::new(Method::Steam, "Steam"),
                SelectOption::new(Method::Proton, "Proton"),
                SelectOption::new(Method::Native, "Native").disabled(true),
            ],
            value.method.as_ref(),
        )
        .label("Launch method")
        .placeholder("Choose…")
        .invalid(status(LaunchField::Method).invalid())
        .on_change(move |m, _, cx| {
            let m = *m;
            Self::edit(cx, &v1, LaunchField::Method, |s| s.method = Some(m));
        })
        .build(&mut self.focus, window, cx);
        let proton = Combobox::new(
            "proton",
            &self.proton,
            [
                "GE-Proton9-20",
                "GE-Proton10-4",
                "Proton 9.0",
                "Proton Experimental",
            ]
            .into_iter()
            .map(|name| SelectOption::new(SharedString::from(name), name))
            .collect(),
            value.proton.as_ref(),
        )
        .label("Proton version")
        .placeholder("Search versions")
        .on_change(move |p, _, cx| {
            let p = p.clone();
            Self::edit(cx, &v2, LaunchField::Proton, |s| s.proton = Some(p));
        })
        .build(&mut self.focus, window, cx);
        let fps = NumberInput::new(
            "fps",
            &self.fps,
            value.fps_limit,
            NumberSpec::integer(0.0, 360.0).with_step(5.0),
        )
        .label("FPS limit")
        .invalid(status(LaunchField::FpsLimit).invalid())
        .on_change(move |n, _, cx| Self::edit(cx, &v3, LaunchField::FpsLimit, |s| s.fps_limit = n))
        .build(&mut self.focus, window, cx);
        let env = KeyValueTable::new("env", &self.env, &value.env)
            .label("Environment variables")
            .key_placeholder("Name")
            .value_placeholder("Value")
            .add_label("Add variable")
            .on_change(move |rows, _, cx| Self::edit(cx, &v4, LaunchField::Env, |s| s.env = rows))
            .build(&mut self.focus, window, cx);
        let api_key = SecretInput::new("api-key", &self.api_key, &value.api_key)
            .label("SteamGridDB API key")
            .placeholder("Paste your key")
            .invalid(status(LaunchField::ApiKey).invalid())
            .on_change(move |key, _, cx| {
                Self::edit(cx, &v5, LaunchField::ApiKey, |s| s.api_key = key);
            })
            .build(&mut self.focus, window, cx);
        vec![
            self.field("method", "Launch method", LaunchField::Method)
                .required(true)
                .child(method)
                .into_any_element(),
            self.field("proton", "Proton version", LaunchField::Proton)
                .help("Type to filter")
                .child(proton)
                .into_any_element(),
            self.field("fps", "FPS limit", LaunchField::FpsLimit)
                .help("0 means no limit")
                .child(fps)
                .into_any_element(),
            self.field("env", "Environment variables", LaunchField::Env)
                .child(env)
                .into_any_element(),
            self.field("api-key", "SteamGridDB API key", LaunchField::ApiKey)
                .child(api_key)
                .into_any_element(),
        ]
    }

    fn save_button(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = super::theme(cx);
        let face = styles::button(&theme, ButtonVariant::Primary, ButtonSize::Regular)
            .apply(div().id("button-face"), true)
            .flex()
            .items_center()
            .child("Save");
        let view = cx.weak_entity();
        Focusable::new("save", Zone::Content, A11y::new(Role::Button, "Save"), face)
            .on_activate(move |_, cx| {
                view.update(cx, |gallery, cx| {
                    // A Save during an in-flight submit returns `None`; keep that submit's id.
                    if let Some((id, _)) = gallery.form.begin_submit() {
                        gallery.pending = Some(id);
                    }
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx)
    }
}

impl Render for FormGallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let theme = super::theme(cx);
        let view = cx.weak_entity();
        let tabs = TabStrip::new(
            "section",
            vec![
                Tab::new(Section::Launch, "Launch"),
                Tab::new(Section::Artwork, "Artwork"),
                Tab::new(Section::Advanced, "Advanced").disabled(true),
            ],
            self.section,
        )
        .on_select(move |section, _, cx| {
            let section = *section;
            view.update(cx, |gallery, cx| {
                gallery.section = section;
                cx.notify();
            })
            .ok();
        })
        .build(&mut self.focus, window, cx);
        let controls = self.controls(window, cx);
        let save = self.save_button(window, cx);
        let footer = div()
            .flex()
            .items_center()
            .gap(theme.spacing(12.0))
            .child(save)
            .child(AutosaveChip::new("gallery", AutosaveStatus::of(&self.form)));
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(theme.spacing(16.0))
            .p(theme.spacing(24.0))
            .bg(theme.color(crate::theme::ColorToken::Bg))
            .text_color(theme.color(crate::theme::ColorToken::Text))
            .child(tabs)
            .children(controls)
            .child(footer);
        self.focus
            .install(root, |gallery: &mut Self| &mut gallery.focus, cx)
    }
}

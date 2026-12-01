//! A form of real GPUI Kit widgets (`Input`, `Select`) in the crosshook focus layer, shared by
//! the `focus_kit` example (a real display) and the `focus_kit` tests (headless).
//!
//! Layout, in Tab order:
//!
//! ```text
//! sidebar   | content
//! nav.home  | search (Input)  proton (Select)  launch (button)
//!           | notes (Input)   save (button)
//! ```

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
};
use gpui_kit::component::{
    input::{Input, InputState},
    select::{SearchableVec, Select, SelectEvent, SelectState},
    IndexPath,
};

pub const PROTONS: [&str; 3] = ["GE-Proton10-4", "Proton 10.0", "Proton Experimental"];

/// What the form saw: activations of its own buttons and confirmed Select values.
pub type Log = Rc<RefCell<Vec<String>>>;

pub struct Form {
    pub focus: FocusLayer,
    pub search: Entity<InputState>,
    pub notes: Entity<InputState>,
    pub proton: Entity<SelectState<SearchableVec<&'static str>>>,
    /// The Select's trigger handle. `SelectState::focus_handle` returns the list's handle while
    /// the menu is open, so the trigger's is captured once, while it is closed.
    proton_handle: FocusHandle,
    pub log: Log,
    /// Also print every log line (the real-display example).
    echo: bool,
}

impl Form {
    pub fn new(echo: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search..."));
        let notes = cx.new(|cx| InputState::new(window, cx).placeholder("Notes"));
        let proton = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(PROTONS.to_vec()),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let proton_handle = proton.read(cx).focus_handle(cx);
        let log = Log::default();
        let sink = log.clone();
        cx.subscribe(&proton, move |_, _, event: &SelectEvent<_>, _| {
            let SelectEvent::Confirm(value) = event;
            record(
                &sink,
                echo,
                format!("select proton {}", value.unwrap_or("-")),
            );
        })
        .detach();
        Self {
            focus: FocusLayer::new("form", cx),
            search,
            notes,
            proton,
            proton_handle,
            log,
            echo,
        }
    }

    /// Whether the Select's menu is open (the list's handle, not the trigger's, is then the
    /// Select's focus handle).
    pub fn proton_is_open(&self, cx: &gpui::App) -> bool {
        self.proton.read(cx).focus_handle(cx) != self.proton_handle
    }

    fn button(&self, id: &'static str, zone: Zone, label: &'static str) -> Focusable {
        let (log, echo) = (self.log.clone(), self.echo);
        Focusable::new(id, zone, A11y::new(Role::Button, label), boxed(label, 120.))
            .on_activate(move |_, _| record(&log, echo, format!("activate {id}")))
    }

    fn input(&self, id: &'static str, state: &Entity<InputState>, cx: &Context<Self>) -> Focusable {
        Focusable::new(
            id,
            Zone::Content,
            A11y::new(Role::TextInput, id),
            div().w(px(240.)).child(Input::new(state)),
        )
        .handle(state.read(cx).focus_handle(cx))
    }
}

fn record(log: &Log, echo: bool, line: String) {
    if echo {
        println!("{line}");
    }
    log.borrow_mut().push(line);
}

fn boxed(label: impl Into<SharedString>, width: f32) -> impl IntoElement {
    div()
        .w(px(width))
        .h(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .child(label.into())
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let home = self.button("nav.home", Zone::Sidebar, "Home");
        let search = self.input("search", &self.search, cx);
        let proton = Focusable::new(
            "proton",
            Zone::Content,
            A11y::new(Role::ComboBox, "Proton"),
            div().w(px(240.)).child(Select::new(&self.proton)),
        )
        .handle(self.proton_handle.clone());
        let launch = self.button("launch", Zone::Content, "Launch");
        let notes = self.input("notes", &self.notes, cx);
        let save = self.button("save", Zone::Content, "Save");

        let focus = &mut self.focus;
        let mut build = |f: Focusable| -> AnyElement { f.build(focus, window, cx) };
        // Built in Tab order.
        let home = build(home);
        let search = build(search);
        let proton = build(proton);
        let launch = build(launch);
        let notes = build(notes);
        let save = build(save);

        let row = || div().flex().gap(px(24.)).items_center();
        let root = div()
            .size_full()
            .p(px(24.))
            .flex()
            .gap(px(48.))
            .child(div().flex().flex_col().child(home))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(24.))
                    .child(row().child(search).child(proton).child(launch))
                    // `save` sits under the Select, so Up and Down cross it.
                    .child(row().child(notes).child(save)),
            );
        self.focus
            .install(root, |form: &mut Form| &mut form.focus, cx)
    }
}

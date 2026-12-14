use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crosshook_view_model::profile::exchange::suggested_file_name;
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::{A11y, ModalZone, Role};
use crosshook_widgets::overlay::{
    DialogRole, DismissPolicy, ModalId, ModalSpec, Overlays, ToastSpec,
};
use crosshook_widgets::r#virtual::{Layout, VirtualList, VirtualListState};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, px, Context, EventEmitter, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _,
};

use crate::bridge;
use crate::bridge::community::CommunityPort;
use crate::platform::dialogs::{self, FileDialogRequest, FileDialogs, FileFilter};

pub(crate) struct ExportClosed;

pub(crate) struct ExportPicker {
    port: Rc<dyn CommunityPort>,
    dialogs: Rc<dyn FileDialogs>,
    overlays: Overlays,
    names: Option<Result<Arc<Vec<String>>, ServiceError>>,
    rows: VirtualListState,
    modal: Option<ModalId>,
    exporting: bool,
}

impl EventEmitter<ExportClosed> for ExportPicker {}

impl ExportPicker {
    pub(crate) fn new(
        port: Rc<dyn CommunityPort>,
        dialogs: Rc<dyn FileDialogs>,
        overlays: Overlays,
        cx: &mut Context<Self>,
    ) -> Self {
        bridge::call(
            cx,
            port.export_profile_names(),
            |picker: &mut Self, result, cx| {
                picker.names = Some(result.map(Arc::new));
                cx.notify();
            },
        )
        .detach();
        Self {
            port,
            dialogs,
            overlays,
            names: None,
            rows: VirtualListState::new(Layout::Rows { height: px(40.) }, 0),
            modal: None,
            exporting: false,
        }
    }

    pub(crate) fn show(&mut self, cx: &mut Context<Self>) {
        let closed = cx.weak_entity();
        let target = cx.weak_entity();
        let spec = ModalSpec::new("Export Community profile")
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .on_dismiss(move |_, _, _, cx| {
                _ = closed.update(cx, |picker, cx| {
                    picker.modal = None;
                    if !picker.exporting {
                        cx.emit(ExportClosed);
                    }
                });
            });
        self.modal = self.overlays.open_modal(
            spec,
            move |modal, focus, window, cx| {
                let Some(entity) = target.upgrade() else {
                    return div().into_any_element();
                };
                let theme = Theme::global(cx).clone();
                let picker = entity.read(cx);
                let names = picker.names.clone();
                let rows = picker.rows.clone();
                let body = match names {
                    Some(Ok(names)) if !names.is_empty() => {
                        rows.set_count(names.len());
                        rows.set_row_height(theme.scaled(40.));
                        let visible = names.clone();
                        let list = VirtualList::new(
                            "community.export.profiles",
                            "Saved profiles",
                            &rows,
                            move |item, _, _| {
                                let name = sanitize(&visible[item.index], 130, "Unnamed profile");
                                div()
                                    .id(gpui::ElementId::NamedInteger(
                                        "community.export.row".into(),
                                        item.index as u64,
                                    ))
                                    .role(gpui::Role::ListItem)
                                    .aria_label(format!("Export {name}"))
                                    .child(name)
                                    .into_any_element()
                            },
                        )
                        .on_activate({
                            let target = target.clone();
                            move |index, _, cx| {
                                if let Some(name) = names.get(index).cloned() {
                                    _ = target.update(cx, |picker, cx| picker.choose(name, cx));
                                }
                            }
                        });
                        let list =
                            focus.with_modal_scope(ModalZone::Overlay, modal.layer, |focus| {
                                list.build(focus, window, cx)
                            });
                        div().h(theme.scaled(240.)).child(list).into_any_element()
                    }
                    Some(Ok(_)) => div()
                        .child("Create a profile before exporting.")
                        .into_any_element(),
                    Some(Err(error)) => div().child(error.message).into_any_element(),
                    None => div().child("Loading saved profiles…").into_any_element(),
                };
                let cancel = modal
                    .focusable(
                        "cancel",
                        A11y::new(Role::Button, "Cancel"),
                        styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
                            .apply(div().id("button-face"), true)
                            .child("Cancel"),
                    )
                    .on_activate({
                        let target = target.clone();
                        move |_, cx| {
                            _ = target.update(cx, |picker, cx| {
                                if let Some(modal) = picker.modal.take() {
                                    picker.overlays.close(modal, cx);
                                }
                            });
                        }
                    })
                    .build(focus, window, cx);
                div()
                    .p(theme.spacing(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(12.0))
                    .child(body)
                    .child(cancel)
                    .into_any_element()
            },
            cx,
        );
        if self.modal.is_none() {
            cx.emit(ExportClosed);
        }
    }

    fn choose(&mut self, profile: String, cx: &mut Context<Self>) {
        if self.exporting {
            return;
        }
        self.exporting = true;
        let suggest = suggested_file_name(&profile, "json");
        let request = FileDialogRequest::save_file("Export Community profile", Some(&suggest))
            .filter(FileFilter::new("JSON", &["json"]));
        // Close the profile picker before parenting the real SaveFile portal.
        if let Some(modal) = self.modal.take() {
            self.overlays.close(modal, cx);
        }
        let weak = cx.weak_entity();
        let dispatched = Rc::new(Cell::new(false));
        let picked = dispatched.clone();
        let flow = dialogs::choose_with_access(
            self.dialogs.clone(),
            &self.overlays,
            request,
            move |paths, mode, cx| {
                if let Some(path) = paths.into_iter().next() {
                    picked.set(true);
                    _ = weak.update(cx, |picker, cx| {
                        let work = picker.port.export_community_profile(profile, path, mode);
                        bridge::call(cx, work, |picker: &mut Self, result, cx| {
                            let toast = match result {
                                Ok(_) => ToastSpec::success("Community profile exported"),
                                Err(error) => ToastSpec::error("Community profile export failed")
                                    .body(error.message),
                            };
                            picker.overlays.toast(toast, cx);
                            cx.emit(ExportClosed);
                        })
                        .detach();
                    });
                }
            },
            cx,
        );
        cx.spawn(async move |picker, cx| {
            flow.await;
            if !dispatched.get() {
                _ = picker.update(cx, |_, cx| cx.emit(ExportClosed));
            }
        })
        .detach();
    }
}

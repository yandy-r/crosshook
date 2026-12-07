//! The install review's discovered executables: one culled list (YAN-3237).

use crosshook_widgets::focus::ModalZone;
use crosshook_widgets::r#virtual::{ItemContext, VirtualList};
use gpui::StatefulInteractiveElement as _;

use super::review_content::Shown;
use super::*;

/// Height of one discovered-executable row before scaling: its name over its one-line path.
pub(super) const CANDIDATE_ROW_HEIGHT: f32 = 52.0;
/// Most candidate rows shown before the list scrolls.
const VISIBLE_CANDIDATES: usize = 5;

/// The discovered executables as one culled list (YAN-3237). A fresh Proton prefix alone holds
/// dozens of executables; drawing each as a card with its wrapped path put the review's first
/// frames over budget, so only the rows in view are built and each path is one line,
/// shortened in the middle. The list is one focus stop: the arrows move over every candidate,
/// Enter or a click selects one, and the full path stays in the row's accessible name and in
/// the Final executable field once selected.
pub(super) fn candidate_list(
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
    theme: &Theme,
    shown: &Shown,
    state: &Rc<RefCell<Option<ReviewSession>>>,
    rows: &VirtualListState,
    weak: &WeakEntity<InstallScreen>,
) -> AnyElement {
    let row_height = theme.scaled(CANDIDATE_ROW_HEIGHT);
    rows.set_count(shown.candidates.len());
    rows.set_row_height(row_height);
    let list_id = mcx.focus_id(CANDIDATES);
    let render = {
        let theme = theme.clone();
        let candidates = shown.candidates.clone();
        let selected = shown.selected;
        #[cfg(any(test, feature = "test-support"))]
        let list_key = list_id.as_str().to_owned();
        move |item: ItemContext, _: &mut Window, _cx: &mut App| -> AnyElement {
            let Some(candidate) = candidates.get(item.index) else {
                return div().into_any_element();
            };
            let row = candidate_row(&theme, candidate, selected, item, candidates.len());
            #[cfg(any(test, feature = "test-support"))]
            if _cx
                .try_global::<crosshook_widgets::a11y::snapshot::Recorder>()
                .is_some()
            {
                crosshook_widgets::a11y::snapshot::record_element(
                    format!("{list_key}.row.{}", item.index),
                    Some(list_key.clone()),
                    &row,
                    item.focused,
                    _cx,
                );
            }
            row.into_any_element()
        }
    };
    let activate_state = state.clone();
    let activate_screen = weak.clone();
    let candidates = shown.candidates.clone();
    let list = focus.with_modal_scope(ModalZone::Overlay, mcx.layer, |focus| {
        VirtualList::new(list_id.clone(), "Discovered executables", rows, render)
            .on_activate(move |position, _, cx| {
                let Some(index) = candidates.get(position).map(|candidate| candidate.index) else {
                    return;
                };
                if let Some(session) = activate_state.borrow_mut().as_mut() {
                    // A pending save keeps the draft it is saving.
                    if session.saving {
                        return;
                    }
                    session.edit_draft(|draft| {
                        draft.select_candidate(index);
                    });
                }
                activate_screen
                    .update(cx, |screen, cx| {
                        screen.send_install(InstallIntent::SelectCandidate { index }, cx);
                    })
                    .ok();
            })
            .build(focus, window, cx)
    });
    let visible = shown.candidates.len().min(VISIBLE_CANDIDATES) as f32;
    div()
        .h(row_height * visible + theme.scaled(2.0))
        .border(theme.scaled(1.0))
        .border_color(theme.color(ColorToken::Border))
        .rounded(theme.length(LengthToken::RadiusMd))
        .overflow_hidden()
        .child(list)
        .into_any_element()
}

/// One candidate row: its name (and the recommendation) over its path on one line.
fn candidate_row(
    theme: &Theme,
    candidate: &crosshook_view_model::install::InstallCandidate,
    selected: Option<usize>,
    item: ItemContext,
    count: usize,
) -> gpui::Stateful<gpui::Div> {
    let label = candidate_label(candidate);
    let is_selected = selected == Some(candidate.index);
    div()
        .id(("install-review-candidate", item.index))
        .role(gpui::Role::ListItem)
        .aria_label(format!("{label}, {}", one_line(&candidate.path, 400)))
        .aria_position_in_set(item.index + 1)
        .aria_size_of_set(count)
        .aria_selected(is_selected)
        .when(
            item.focused,
            gpui::StatefulInteractiveElement::aria_active_descendant,
        )
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .justify_center()
        .px(theme.spacing(10.0))
        .border_l(theme.scaled(3.0))
        .border_color(if is_selected {
            theme.color(ColorToken::Accent)
        } else {
            gpui::transparent_black()
        })
        .when(item.cursor, |row| row.bg(theme.color(ColorToken::Surface)))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .whitespace_nowrap()
                .text_ellipsis()
                .overflow_hidden()
                .child(label),
        )
        .child(
            styles::text(theme, TextRole::Mono)
                .apply(div())
                .whitespace_nowrap()
                .text_ellipsis_middle()
                .overflow_hidden()
                .child(one_line(&candidate.path, 400)),
        )
}

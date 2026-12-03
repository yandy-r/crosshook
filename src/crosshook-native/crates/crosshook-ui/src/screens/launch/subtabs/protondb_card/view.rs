//! The ProtonDB card's body: the shared widget
//! (`crosshook_widgets::protondb::ProtonDbCard`) fed with the card entity's
//! state and wired to [`ProtonDbCard`] and [`LaunchSubTabs`], which run what a
//! click asks for. The widget draws every ProtonDB string through the
//! one-line sanitizer.

use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::protondb::ProtonDbCard as CardView;
use gpui::{AnyElement, App, Entity, Window};

use super::{ProtonDbCard, PREFIX};
use crate::screens::launch::subtabs::LaunchSubTabs;

/// The card for the tabs' shown profile, or `None` while it is hidden.
pub(crate) fn build(
    tabs: &Entity<LaunchSubTabs>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let card = tabs.read(cx).protondb()?.clone();
    // Nothing changes the profile while the Environment tab shows another
    // one or waits for a switch.
    let editable = tabs.read(cx).protondb_editable(cx);
    let (state, trainer_version, can_open) = {
        let card = card.read(cx);
        (
            card.state().clone(),
            card.trainer_version().map(str::to_owned),
            card.can_open_source(),
        )
    };
    let (refresh, open) = (card.downgrade(), card.downgrade());
    let (copy, dismiss) = (card.downgrade(), card.downgrade());
    let (apply, accept) = (tabs.downgrade(), tabs.downgrade());
    CardView::new(PREFIX, &state, chrono::Utc::now())
        .trainer_version(trainer_version.as_deref())
        .editable(editable)
        .can_open(can_open)
        .on_refresh(move |_, cx| {
            refresh.update(cx, ProtonDbCard::refresh).ok();
        })
        .on_open(move |_, cx| {
            open.update(cx, ProtonDbCard::open_source).ok();
        })
        .on_copy(move |key, text, _, cx| {
            let (key, text) = (key.to_owned(), text.to_owned());
            copy.update(cx, |card, cx| card.copy(key, text, cx)).ok();
        })
        .on_dismiss(move |key, _, cx| {
            let key = key.to_owned();
            dismiss.update(cx, |card, cx| card.dismiss(key, cx)).ok();
        })
        .on_apply(move |group, key, _, cx| {
            let (group, key) = (group.clone(), key.to_owned());
            apply
                .update(cx, |tabs, cx| tabs.protondb_apply(group, key, cx))
                .ok();
        })
        .on_accept(move |acceptance, _, cx| {
            accept
                .update(cx, |tabs, cx| tabs.protondb_accept(acceptance, cx))
                .ok();
        })
        .build(focus, window, cx)
}

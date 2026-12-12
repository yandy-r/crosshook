use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::hero::{LoadedDllHook, DLL_PICKER};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::editor::PickerSpec;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use gpui::TestAppContext;

use super::super::tests::{tab_with, Fake};
use crate::bridge::{FileChooser, LocalFuture};

/// Answers every Browse with `answer` and records the specs it was given.
struct FakeChooser {
    answer: Result<Option<String>, ServiceError>,
    specs: RefCell<Vec<PickerSpec>>,
}

impl FileChooser for FakeChooser {
    fn choose(&self, spec: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        self.specs.borrow_mut().push(spec);
        Box::pin(ready(self.answer.clone()))
    }
}

fn browse(
    answer: Result<Option<String>, ServiceError>,
    cx: &mut TestAppContext,
) -> (Fake, gpui::Entity<super::TrainerTab>, Rc<FakeChooser>) {
    let fake = Fake::default();
    let tab = tab_with(fake.clone(), cx);
    let chooser = Rc::new(FakeChooser {
        answer,
        specs: RefCell::new(Vec::new()),
    });
    tab.update(cx, |tab, cx| {
        tab.set_dll_chooser(Some(chooser.clone()));
        tab.sync_profile("Synthetic Quest", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    tab.update(cx, |tab, cx| {
        tab.draft
            .as_mut()
            .unwrap()
            .injection
            .loaded_hooks
            .push(LoadedDllHook {
                id: "hook-1".into(),
                name: "Loaded DLL hook".into(),
                path: String::new(),
                enabled: true,
            });
        tab.browse_hook_dll("hook-1".into(), cx);
    });
    cx.run_until_parked();
    (fake, tab, chooser)
}

fn hook_path(tab: &gpui::Entity<super::TrainerTab>, cx: &mut TestAppContext) -> String {
    tab.read_with(cx, |tab, _| {
        tab.draft.as_ref().unwrap().injection.loaded_hooks[0]
            .path
            .clone()
    })
}

#[gpui::test]
fn a_confirmed_dll_pick_fills_the_hook_path_and_autosaves(cx: &mut TestAppContext) {
    let (fake, tab, chooser) = browse(Ok(Some("/games/hooks/d3d9.dll".into())), cx);
    // The DLL picker is the one that remembers picks in the DLL list.
    assert_eq!(*chooser.specs.borrow(), [DLL_PICKER]);
    assert_eq!(hook_path(&tab, cx), "/games/hooks/d3d9.dll");
    tab.update(cx, super::super::TrainerTab::flush);
    cx.run_until_parked();
    let saved = fake.last_saved().expect("the pick is written");
    assert_eq!(
        saved.injection.loaded_hooks[0].path,
        "/games/hooks/d3d9.dll"
    );
}

#[gpui::test]
fn a_cancelled_dll_pick_changes_nothing(cx: &mut TestAppContext) {
    let (_, tab, _) = browse(Ok(None), cx);
    assert_eq!(hook_path(&tab, cx), "");
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.dll_browse_error.clone()),
        None
    );
}

#[gpui::test]
fn a_failed_dll_pick_reports_why_and_keeps_the_path(cx: &mut TestAppContext) {
    let error = ServiceError::new(ServiceErrorKind::Unavailable, "No chooser.");
    let (_, tab, _) = browse(Err(error), cx);
    assert_eq!(hook_path(&tab, cx), "");
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.dll_browse_error.clone()),
        Some("No chooser.".to_owned())
    );
}

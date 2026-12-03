//! Section edits through the real Settings controls (M3-06): a checkbox in
//! General, the renderer select and the UI scale text in Appearance reach the
//! settings service as typed partial patches, and a failed save shows the
//! section's error with a Retry that resends the patch.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::error::{ServiceError, ServiceErrorKind};
use crosshook_view_model::settings::{
    PageEffect, PageIntent, RendererChoice, SectionSave, SettingsPageModel, SettingsPatch,
    SettingsSection, SettingsSnapshot,
};
use crosshook_widgets::focus::FocusId;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::nav_focus_id;
use super::tests::{open_with_runner, page, press};
use crate::bridge::{EffectRunner, LocalFuture};
use crate::shell::Shell;

/// What the fake settings service saw, and whether its saves fail.
#[derive(Default)]
pub(super) struct PageLog {
    pub(super) effects: Vec<PageEffect>,
    /// When set, every section save answers with this message.
    pub(super) fail: Option<&'static str>,
}

/// The page's effect runner: loads defaults and answers each section save
/// at once (the bridge's debounce is not part of the page).
pub(super) struct FakeService(pub(super) Rc<RefCell<PageLog>>);

impl EffectRunner<SettingsPageModel> for FakeService {
    fn run(&self, effect: PageEffect) -> LocalFuture<Option<PageIntent>> {
        let mut log = self.0.borrow_mut();
        log.effects.push(effect.clone());
        let answer = match effect {
            PageEffect::Load => Some(PageIntent::Loaded(SettingsSnapshot::default())),
            PageEffect::SaveSection { section, id, .. } => Some(PageIntent::SaveFinished {
                section,
                id,
                result: match log.fail {
                    Some(message) => Err(ServiceError::new(ServiceErrorKind::Io, message)),
                    None => Ok(SettingsSnapshot::default()),
                },
            }),
            _ => None,
        };
        Box::pin(ready(answer))
    }
}

pub(super) fn open_page(
    cx: &mut TestAppContext,
    section: SettingsSection,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<RefCell<PageLog>>) {
    let log = Rc::new(RefCell::new(PageLog::default()));
    let (view, cx, _) = open_with_runner(cx, section, Rc::new(FakeService(log.clone())));
    (view, cx, log)
}

/// The patches of every save the page sent for `section`, in order.
fn patches(log: &Rc<RefCell<PageLog>>, wanted: SettingsSection) -> Vec<SettingsPatch> {
    log.borrow()
        .effects
        .iter()
        .filter_map(|effect| match effect {
            PageEffect::SaveSection { section, patch, .. } if *section == wanted => {
                Some((**patch).clone())
            }
            _ => None,
        })
        .collect()
}

fn save_state(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
    section: SettingsSection,
) -> SectionSave {
    page(view, cx).read_with(cx, |s, _| s.view_model().save_state(section))
}

fn section(view: &Entity<Shell>, cx: &mut VisualTestContext) -> SettingsSection {
    page(view, cx).read_with(cx, |s, _| s.view_model().section())
}

fn drawn(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) -> bool {
    let id = FocusId::from(id.to_owned());
    view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx))
}

#[gpui::test]
fn edits_through_the_controls_send_each_sections_patch(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::General);
    assert_eq!(log.borrow().effects, [PageEffect::Load]);

    // General: Enter on the auto-load checkbox saves only that field.
    press(&view, cx, "settings.general.auto-load");
    assert_eq!(
        patches(&log, SettingsSection::General),
        [SettingsPatch {
            auto_load_last_profile: Some(true),
            ..SettingsPatch::default()
        }]
    );
    assert_eq!(
        save_state(&view, cx, SettingsSection::General),
        SectionSave::Saved
    );

    // Appearance through its nav entry, then the renderer select: open, Down, pick.
    press(&view, cx, nav_focus_id(SettingsSection::Appearance));
    assert_eq!(section(&view, cx), SettingsSection::Appearance);
    press(&view, cx, "settings.appearance.renderer");
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let renderer = patches(&log, SettingsSection::Appearance);
    assert_eq!(
        renderer,
        [SettingsPatch {
            renderer: Some(RendererChoice::Vulkan),
            ..SettingsPatch::default()
        }],
        "the renderer pick is the only Appearance field saved"
    );
    let restart = page(&view, cx).read_with(cx, |s, _| s.view_model().restart_needed());
    assert!(restart, "a renderer change asks for a restart");

    // UI scale: replace the text by keystrokes; the last save carries 1.25.
    assert!(drawn(&view, cx, "settings.appearance.scale"));
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("1.25");
    cx.run_until_parked();
    let last = patches(&log, SettingsSection::Appearance)
        .pop()
        .expect("an Appearance save");
    assert_eq!(last.ui_scale, Some(1.25), "{last:?}");
    assert_eq!(
        save_state(&view, cx, SettingsSection::Appearance),
        SectionSave::Saved
    );
    assert!(
        patches(&log, SettingsSection::General).len() == 1,
        "Appearance edits never resave General"
    );
}

#[gpui::test]
fn a_failed_save_shows_the_section_error_and_retry_resends(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::General);
    log.borrow_mut().fail = Some("the settings file is read-only");

    press(&view, cx, "settings.general.auto-load");
    assert_eq!(
        save_state(&view, cx, SettingsSection::General),
        SectionSave::Failed("the settings file is read-only".into())
    );
    let retry = "settings.general.retry";
    assert!(drawn(&view, cx, retry), "the failed section offers Retry");

    // Retry while the service still fails: still failed, one more attempt.
    press(&view, cx, retry);
    assert_eq!(patches(&log, SettingsSection::General).len(), 2);
    assert!(matches!(
        save_state(&view, cx, SettingsSection::General),
        SectionSave::Failed(_)
    ));

    // The service recovers: Retry resends the same patch and the error clears.
    log.borrow_mut().fail = None;
    press(&view, cx, retry);
    let sent = patches(&log, SettingsSection::General);
    assert_eq!(sent.len(), 3);
    let expected = SettingsPatch {
        auto_load_last_profile: Some(true),
        ..SettingsPatch::default()
    };
    assert!(sent.iter().all(|patch| *patch == expected), "{sent:?}");
    assert_eq!(
        save_state(&view, cx, SettingsSection::General),
        SectionSave::Saved
    );
    assert!(!drawn(&view, cx, retry), "Retry leaves with the error");
}

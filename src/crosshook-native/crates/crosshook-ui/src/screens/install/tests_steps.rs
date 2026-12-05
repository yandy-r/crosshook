//! The Install form's step sub-tabs (YAN-3041; Classic `InstallGamePanel`):
//! the strip selects by keyboard, only the selected step's fields are drawn,
//! the footer stays reachable on every step, and the step survives Reset.

use crosshook_view_model::install::{InstallField, InstallIntent, InstallStep};
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use super::tests_support::*;
use super::INSTALL_PREFIX;

impl Opened<'_> {
    fn drawn(&mut self, id: &str) -> bool {
        let target = FocusId::from(id.to_owned());
        let done = self.shell.update_in(self.cx, |shell, window, cx| {
            shell.focus_control(&target, window, cx)
        });
        self.cx.run_until_parked();
        done
    }

    fn selected_step(&self) -> InstallStep {
        self.screen
            .read_with(self.cx, |screen, _| screen.install_step())
    }
}

fn field_id(field: InstallField) -> String {
    format!("{INSTALL_PREFIX}{}", field.id())
}

#[gpui::test]
fn the_strip_switches_steps_and_only_the_selected_step_is_drawn(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    assert_eq!(o.selected_step(), InstallStep::Identity);
    assert!(o.drawn(&field_id(InstallField::ProfileName)));
    assert!(!o.drawn(&field_id(InstallField::InstallerPath)));
    // Arrows move along the strip from its selected tab.
    assert!(o.drawn("install.game.steps.0"));
    o.key("right");
    assert_eq!(o.selected_step(), InstallStep::Runtime);
    assert!(o.drawn(&field_id(InstallField::PrefixPath)));
    assert!(!o.drawn(&field_id(InstallField::ProfileName)));
    assert!(o.drawn("install.game.steps.1"));
    o.key("end");
    assert_eq!(o.selected_step(), InstallStep::InstallerReview);
    assert!(o.drawn(&field_id(InstallField::InstallerPath)));
    // The footer is outside the steps: reachable on every step.
    assert!(o.drawn(&format!("{INSTALL_PREFIX}reset")));
}

#[gpui::test]
fn steps_never_gate_and_the_step_survives_reset(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    // An empty form still lets every step open.
    for step in InstallStep::ALL {
        o.step(step);
        assert_eq!(o.selected_step(), step);
    }
    o.step(InstallStep::Media);
    o.set(InstallField::CustomCoverArtPath, "/art/cover.png");
    o.send_install(InstallIntent::Reset);
    assert_eq!(
        o.selected_step(),
        InstallStep::Media,
        "Classic keeps the tab"
    );
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .install_model()
            .field_text(InstallField::CustomCoverArtPath)
            .to_owned()),
        ""
    );
}

#[gpui::test]
fn a_field_error_on_a_hidden_step_selects_that_step(cx: &mut TestAppContext) {
    use crosshook_view_model::install::{InstallValidationError, InstallValidationOutcome};
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.step(InstallStep::Media);
    o.install.0.borrow_mut().validate = Some(InstallValidationOutcome::Invalid(
        InstallValidationError::InstallerPathNotWindowsExecutable,
    ));
    o.start();
    assert_eq!(o.selected_step(), InstallStep::InstallerReview);
    assert!(o.drawn(&field_id(InstallField::InstallerPath)));
    // A later edit elsewhere does not pull the user back.
    o.step(InstallStep::Media);
    o.set(InstallField::CustomCoverArtPath, "/art/cover.png");
    assert_eq!(o.selected_step(), InstallStep::Media);
}

#[gpui::test]
fn the_required_hint_names_the_step_of_the_missing_field(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.set(InstallField::ProfileName, "game");
    o.set(InstallField::DisplayName, "Game");
    let hint = |o: &Opened<'_>| o.screen.read_with(o.cx, |screen, _| screen.required_hint());
    let shown = hint(&o);
    assert!(
        shown.starts_with("Complete required fields (first missing: "),
        "{shown}"
    );
    assert!(shown.ends_with(" step."), "{shown}");
    // On the step that holds it, the hint is Classic's text alone.
    let missing = o.screen.read_with(o.cx, |screen, _| {
        screen
            .install_model()
            .required_fields()
            .first_missing()
            .map(|field| field.field)
    });
    o.step(InstallStep::of(missing.expect("a field is missing")));
    assert!(!hint(&o).contains(" step."), "{}", hint(&o));
}

use super::*;
use crate::overlay::view::modal::DEFAULT_MODAL_LABEL;

#[test]
fn fields_set_directly_are_sanitized_again_at_the_boundary() {
    let mut confirm = ConfirmSpec::new("Delete", "Sure?");
    confirm.title = "evil\u{202E}gpj.exe\nline".to_owned();
    confirm.confirm_label = "\u{200B}".to_owned();
    let confirm = confirm.sanitized();
    assert_eq!(confirm.title, "evil gpj.exe line");
    assert_eq!(confirm.confirm_label, DEFAULT_CONFIRM_LABEL);

    let mut alert = AlertSpec::new("Saved", "Done");
    alert.body = "a\tb\r\nc".to_owned();
    assert_eq!(alert.sanitized().body, "a b c");
}

#[test]
fn a_dialog_is_described_by_its_body() {
    let spec = ConfirmSpec::destructive("Delete profile", "This cannot be undone.", "Delete");
    assert_eq!(
        spec.modal_spec().description.as_deref(),
        Some("This cannot be undone.")
    );
    let alert = AlertSpec::new("Saved", "Done").modal_spec();
    assert_eq!(alert.description.as_deref(), Some("Done"));
}

#[test]
fn a_modal_label_is_flattened_with_a_placeholder() {
    assert_eq!(ModalSpec::new("Two\nlines").label.as_ref(), "Two lines");
    assert_eq!(
        ModalSpec::new("\u{202E}").label.as_ref(),
        DEFAULT_MODAL_LABEL
    );
    let mut spec = ModalSpec::new("Ok");
    spec.label = "\u{2066}".into();
    assert_eq!(spec.sanitized().label.as_ref(), DEFAULT_MODAL_LABEL);
}

#[test]
fn a_destructive_confirm_is_a_danger_alert_dialog_focused_on_cancel() {
    let spec = ConfirmSpec::destructive("Delete profile", "This cannot be undone.", "Delete");
    let b = buttons(&spec);
    assert_eq!(b.cancel, ButtonVariant::Secondary);
    assert_eq!(b.confirm, ButtonVariant::Danger);
    assert_eq!(b.initial, "cancel");
    assert_eq!(b.role, DialogRole::AlertDialog);
}

#[test]
fn a_plain_confirm_is_a_primary_dialog_focused_on_cancel() {
    let b = buttons(&ConfirmSpec::new("Apply", "Apply the change?"));
    assert_eq!(b.cancel, ButtonVariant::Secondary);
    assert_eq!(b.confirm, ButtonVariant::Primary);
    assert_eq!(b.initial, "cancel");
    assert_eq!(b.role, DialogRole::Dialog);
}

#[test]
fn confirm_arms_at_exactly_the_delay() {
    let opened = Instant::now();
    assert!(!armed(opened, opened), "not armed at once");
    assert!(
        !armed(opened, opened + Duration::from_millis(399)),
        "not armed at 399 ms"
    );
    assert!(
        armed(opened, opened + Duration::from_millis(400)),
        "armed at 400 ms"
    );
    assert!(armed(opened, opened + Duration::from_secs(10)));
}

#[test]
fn a_clock_before_the_open_time_is_not_armed() {
    let now = Instant::now();
    let opened = now + Duration::from_secs(1);
    assert!(!armed(opened, now), "saturates instead of panicking");
}

#[test]
fn specs_are_flattened_to_one_line_without_bidi_overrides() {
    let confirm =
        ConfirmSpec::destructive("De\u{202E}lete\nit", "line one\nline\ttwo", "Go\u{202E}");
    assert_eq!(confirm.title, "De lete it");
    assert_eq!(confirm.body, "line one line two");
    assert_eq!(confirm.confirm_label, "Go");

    let alert = AlertSpec::new("A\u{202E}B\nC", "x\r\ny");
    assert_eq!(alert.title, "A B C");
    assert_eq!(alert.body, "x y");
}

#[test]
fn long_text_is_bounded() {
    let confirm = ConfirmSpec::new(&"t".repeat(500), &"b".repeat(5000))
        .confirm_label(&"c".repeat(500))
        .cancel_label(&"n".repeat(500));
    assert_eq!(confirm.title.chars().count(), MAX_TITLE_CHARS + 1);
    assert_eq!(confirm.body.chars().count(), MAX_BODY_CHARS + 1);
    assert_eq!(confirm.confirm_label.chars().count(), MAX_LABEL_CHARS + 1);
    assert_eq!(confirm.cancel_label.chars().count(), MAX_LABEL_CHARS + 1);
}

#[test]
fn labels_default_and_empty_labels_fall_back_to_the_default() {
    let confirm = ConfirmSpec::new("t", "b");
    assert_eq!(confirm.confirm_label, "Confirm");
    assert_eq!(confirm.cancel_label, "Cancel");
    assert!(!confirm.destructive);

    let blank = confirm.confirm_label(" \n\u{202E} ").cancel_label("");
    assert_eq!(blank.confirm_label, "Confirm");
    assert_eq!(blank.cancel_label, "Cancel");

    let custom = ConfirmSpec::new("t", "b")
        .confirm_label("Apply")
        .cancel_label("Keep");
    assert_eq!(custom.confirm_label, "Apply");
    assert_eq!(custom.cancel_label, "Keep");

    let alert = AlertSpec::new("t", "b");
    assert_eq!(alert.ok_label, "OK");
    assert_eq!(alert.severity, Severity::Info);
    assert_eq!(alert.severity(Severity::Error).severity, Severity::Error);
}

#[test]
fn a_confirm_modal_opens_on_cancel_and_ignores_outside_clicks() {
    let spec = ConfirmSpec::destructive("Delete", "Sure?", "Delete").modal_spec();
    assert_eq!(spec.label.as_ref(), "Delete");
    assert_eq!(spec.role, DialogRole::AlertDialog);
    assert_eq!(spec.dismiss, DismissPolicy::DIALOG);
    assert_eq!(spec.initial_focus.as_deref(), Some("cancel"));

    let plain = ConfirmSpec::new("Apply", "Sure?").modal_spec();
    assert_eq!(plain.role, DialogRole::Dialog);
    assert_eq!(plain.initial_focus.as_deref(), Some("cancel"));
}

#[test]
fn an_alert_modal_is_an_alert_dialog_focused_on_ok() {
    let spec = AlertSpec::new("Failed", "It broke.").modal_spec();
    assert_eq!(spec.label.as_ref(), "Failed");
    assert_eq!(spec.role, DialogRole::AlertDialog);
    assert_eq!(spec.dismiss, DismissPolicy::DIALOG);
    assert_eq!(spec.initial_focus.as_deref(), Some("ok"));
}

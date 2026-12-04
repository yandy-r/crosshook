//! `classify` over zbus 6's two error-reply shapes: standard
//! `org.freedesktop.DBus.Error.*` names arrive as `Error::FDO`, others as
//! `Error::MethodError` (covered over a real bus by `tests/instance_activation.rs`).

use super::*;

fn fdo(error: zbus::fdo::Error) -> zbus::Error {
    zbus::Error::FDO(Box::new(error))
}

#[test]
fn service_unknown_reply_means_no_owner() {
    let error = fdo(zbus::fdo::Error::ServiceUnknown("gone".to_owned()));
    assert!(matches!(classify(error), CallError::NoOwner));
}

#[test]
fn name_has_no_owner_reply_means_no_owner() {
    let error = fdo(zbus::fdo::Error::NameHasNoOwner("gone".to_owned()));
    assert!(matches!(classify(error), CallError::NoOwner));
}

#[test]
fn other_standard_reply_is_a_rejection_with_name_and_detail() {
    let error = fdo(zbus::fdo::Error::Failed("not CrossHook".to_owned()));
    let CallError::Failed(ActivationError::Rejected(detail)) = classify(error) else {
        panic!("expected a rejection");
    };
    assert_eq!(detail, "org.freedesktop.DBus.Error.Failed: not CrossHook");
}

#[test]
fn non_reply_error_is_a_bus_error() {
    let error = zbus::Error::Failure("socket closed".to_owned());
    assert!(matches!(
        classify(error),
        CallError::Failed(ActivationError::Bus(_))
    ));
}

#[test]
fn peer_detail_drops_control_characters_and_is_bounded() {
    let error = fdo(zbus::fdo::Error::Failed(format!(
        "line one\nline two\u{1b}[31m{}",
        "x".repeat(1000)
    )));
    let CallError::Failed(ActivationError::Rejected(detail)) = classify(error) else {
        panic!("expected a rejection");
    };
    let detail = detail
        .strip_prefix("org.freedesktop.DBus.Error.Failed: ")
        .expect("name prefix");
    assert!(!detail.chars().any(char::is_control));
    assert!(detail.starts_with("line oneline two[31m"));
    assert_eq!(detail.chars().count(), MAX_PEER_DETAIL_CHARS);
}

#[test]
fn peer_detail_drops_bidi_and_line_separators() {
    let detail = peer_detail("safe\u{202E}txt\u{2028}more\u{2067}end");
    assert_eq!(detail, "safetxtmoreend");
}

#[test]
fn peer_detail_redacts_home_paths_even_when_split_by_a_control_byte() {
    let detail = peer_detail("failed at /ho\u{0}me/someone/secret/file");
    assert!(!detail.contains("someone"), "{detail}");
}

use super::*;

fn report(state: &Mutex<bool>, ready: bool, presented: bool) -> String {
    let mut out = Vec::new();
    report_to(state, || ready, presented, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn presented_window_writes_nothing() {
    let state = Mutex::new(false);
    assert_eq!(report(&state, false, true), "");
    assert_eq!(report(&state, false, true), "");
}

#[test]
fn hidden_window_writes_one_line_per_change() {
    let state = Mutex::new(false);
    assert_eq!(
        report(&state, false, false),
        format!("{WINDOW_NOT_PRESENTED}\n")
    );
    assert_eq!(
        report(&state, false, false),
        "",
        "a repeated hidden report is dropped"
    );
    assert_eq!(
        report(&state, false, true),
        format!("{WINDOW_PRESENTED_AGAIN}\n")
    );
    assert_eq!(
        report(&state, false, true),
        "",
        "a repeated presented report is dropped"
    );
    assert_eq!(
        report(&state, false, false),
        format!("{WINDOW_NOT_PRESENTED}\n")
    );
}

#[test]
fn nothing_is_written_after_ready() {
    let state = Mutex::new(false);
    assert_eq!(report(&state, true, false), "");
    assert!(!*state.lock().unwrap(), "state is untouched after READY");
    let hidden = Mutex::new(true);
    assert_eq!(report(&hidden, true, true), "");
    assert!(*hidden.lock().unwrap());
}

#[test]
fn failed_write_keeps_the_state() {
    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let state = Mutex::new(false);
    assert!(report_to(&state, || false, false, &mut Broken).is_err());
    assert!(
        !*state.lock().unwrap(),
        "a failed write is retried on the next report"
    );
    assert_eq!(
        report(&state, false, false),
        format!("{WINDOW_NOT_PRESENTED}\n")
    );
}

#[test]
fn lines_match_the_runner_contract() {
    // scripts/bench/bench_session.py matches these exact lines.
    assert_eq!(WINDOW_NOT_PRESENTED, "BENCH_WAITING: window not presented");
    assert_eq!(
        WINDOW_PRESENTED_AGAIN,
        "BENCH_WAITING: window presented again"
    );
    for line in [WINDOW_NOT_PRESENTED, WINDOW_PRESENTED_AGAIN] {
        assert!(!line.chars().any(char::is_control), "{line:?}");
    }
}

#[test]
fn disabled_gate_is_a_no_op() {
    // The test process never sets CROSSHOOK_BENCH=1 (no bench test mutates the env).
    if bench_enabled() {
        return;
    }
    assert_eq!(report_presentation(false), Ok(()));
    assert!(
        !*HIDDEN_REPORTED.lock().unwrap(),
        "the gate answers before any state change"
    );
}

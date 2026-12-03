// Test fixtures in a temporary directory, off any UI thread.
#![allow(clippy::disallowed_methods)]

use super::*;

fn env(bench: bool, log: Option<&str>, inject: Option<&str>) -> StallEnv {
    StallEnv {
        bench,
        log: log.map(OsString::from),
        inject_ms: inject.map(OsString::from),
    }
}

const SLOW: Duration = Duration::from_millis(17);

#[test]
fn only_a_bench_process_with_an_absolute_log_is_armed() {
    assert_eq!(
        parse_env(env(false, Some("/tmp/stalls"), Some("50"))),
        Ok(None)
    );
    assert_eq!(parse_env(env(true, None, Some("50"))), Ok(None));
    assert_eq!(
        parse_env(env(true, Some("/tmp/stalls"), None)),
        Ok(Some(StallConfig {
            path: "/tmp/stalls".into(),
            inject: None
        }))
    );
    assert_eq!(
        parse_env(env(true, Some("/tmp/stalls"), Some("250"))),
        Ok(Some(StallConfig {
            path: "/tmp/stalls".into(),
            inject: Some(Duration::from_millis(250))
        }))
    );
    for relative in ["stalls", "./stalls", ""] {
        assert!(parse_env(env(true, Some(relative), None)).is_err());
    }
}

#[test]
fn the_injected_stall_is_one_to_one_thousand_ms() {
    for (raw, ms) in [("1", 1), ("16", 16), ("1000", 1000), ("0050", 50)] {
        assert_eq!(
            parse_inject(&raw.into()),
            Ok(Duration::from_millis(ms)),
            "{raw}"
        );
    }
    for raw in [
        "0",
        "1001",
        "",
        " 5",
        "5 ",
        "+5",
        "-5",
        "5ms",
        "1e3",
        "99999999999999999999",
    ] {
        let error = parse_inject(&raw.into()).unwrap_err();
        assert!(error.starts_with(ENV_INJECT_STALL_MS), "{raw}: {error}");
    }
    // A bad injection disarms the whole producer.
    assert!(parse_env(env(true, Some("/tmp/stalls"), Some("0"))).is_err());
}

#[test]
fn labels_keep_only_the_allowed_characters() {
    assert_eq!(sanitize_label("LibraryViewModel"), "LibraryViewModel");
    assert_eq!(
        sanitize_label("a::B<C, D>"),
        "a::B<C,_D>",
        "space becomes an underscore"
    );
    assert_eq!(sanitize_label("x\ny\tz é 1"), "x_y_z___1");
    assert_eq!(sanitize_label(""), "_");
    let long = "a".repeat(MAX_LABEL_CHARS + 50);
    assert_eq!(sanitize_label(&long).chars().count(), MAX_LABEL_CHARS);
    let wide = "é".repeat(MAX_LABEL_CHARS + 1);
    assert_eq!(sanitize_label(&wide), "_".repeat(MAX_LABEL_CHARS));
}

#[test]
fn the_header_names_the_format_and_threshold() {
    assert_eq!(HEADER, "# crosshook-bench-stalls/1 threshold_us=16000\n");
    assert_eq!(TEST_BUDGET.as_micros(), 16_000);
}

#[test]
fn a_line_is_end_ns_elapsed_us_and_label() {
    assert_eq!(
        format_line(123_456_789, Duration::from_micros(16_001), "vm one"),
        "123456789 16001 vm_one\n"
    );
}

#[test]
fn only_updates_strictly_above_the_test_budget_are_written() {
    let mut sink = StallSink::start(Vec::new()).unwrap();
    sink.record(1, Duration::from_millis(1), "fast").unwrap();
    sink.record(2, TEST_BUDGET, "edge").unwrap();
    sink.record(3, TEST_BUDGET + Duration::from_micros(1), "over")
        .unwrap();
    assert_eq!(
        String::from_utf8(sink.out).unwrap(),
        format!("{HEADER}3 16001 over\n")
    );
}

#[test]
fn the_log_stops_after_the_cap_line() {
    let mut sink = StallSink::start(Vec::new()).unwrap();
    for n in 0..MAX_LINES + 5 {
        sink.record(u64::from(n), SLOW, "s").unwrap();
    }
    let text = String::from_utf8(sink.out).unwrap();
    let lines: Vec<_> = text.lines().collect();
    // The header, MAX_LINES stall lines, then the cap.
    assert_eq!(lines.len(), MAX_LINES as usize + 2);
    assert_eq!(lines[0], HEADER.trim_end());
    assert_eq!(lines[1], "0 17000 s");
    assert_eq!(
        lines[MAX_LINES as usize],
        format!("{} 17000 s", MAX_LINES - 1)
    );
    assert_eq!(lines.last(), Some(&"# cap"));
}

#[test]
fn a_failed_write_stops_the_log() {
    /// Accepts `ok` writes, then fails every one.
    struct Broken {
        ok: u32,
        calls: u32,
    }
    impl Write for Broken {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.calls += 1;
            if self.calls <= self.ok {
                Ok(buf.len())
            } else {
                Err(io::Error::other("full"))
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    // A header that cannot be written never arms the producer.
    assert!(StallSink::start(Broken { ok: 0, calls: 0 }).is_err());
    let mut sink = StallSink::start(Broken { ok: 1, calls: 0 }).unwrap();
    assert!(sink.record(1, SLOW, "s").is_err());
    assert!(sink.record(2, SLOW, "s").is_ok());
    assert_eq!(sink.out.calls, 2, "nothing is written after a failure");
}

#[test]
fn the_injection_waits_for_ready_and_fires_once() {
    let mut injection = Injection(Some(Duration::from_millis(40)));
    assert_eq!(injection.take(false), None);
    assert_eq!(injection.take(false), None);
    assert_eq!(injection.take(true), Some(Duration::from_millis(40)));
    assert_eq!(injection.take(true), None);
    assert_eq!(Injection(None).take(true), None);
}

#[test]
fn the_log_is_a_private_append_only_regular_file() {
    use std::os::unix::fs::{symlink, PermissionsExt as _};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stalls.log");
    std::fs::write(&path, "kept\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mut sink = StallSink::start(open_log(&path).unwrap()).unwrap();
    sink.record(9, SLOW, "vm").unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        format!("kept\n{HEADER}9 17000 vm\n")
    );

    let fresh = dir.path().join("fresh.log");
    drop(open_log(&fresh).unwrap());
    let mode = std::fs::metadata(&fresh).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    let link = dir.path().join("link.log");
    symlink(&path, &link).unwrap();
    assert!(open_log(&link).is_err(), "never through a symlink");
    assert!(open_log(dir.path()).is_err(), "a directory is refused");

    let fifo = dir.path().join("fifo");
    let name = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a NUL-terminated path that lives until mkfifo returns.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert!(
        open_log(&fifo).is_err(),
        "a FIFO is refused without blocking"
    );
}

#[test]
fn a_stall_is_over_the_budget_in_the_microseconds_it_is_logged_with() {
    assert!(
        !is_stall(Duration::from_nanos(16_000_400)),
        "logged as 16000 µs"
    );
    assert!(!is_stall(Duration::from_micros(16_000)));
    assert!(is_stall(Duration::from_micros(16_001)));
}

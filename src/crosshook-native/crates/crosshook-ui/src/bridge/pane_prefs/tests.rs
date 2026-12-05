use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crosshook_core::settings::SettingsStore;

use super::*;
use crate::bridge::renderer_policy::read_startup_prefs_from;

mod split_drag;

/// A debounce short enough to keep the tests fast.
const SHORT: Duration = Duration::from_millis(30);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime")
}

fn service(store: &SettingsStore, dir: &tempfile::TempDir) -> SettingsService {
    SettingsService::new(store.clone(), dir.path().join("profiles"))
}

/// A writer on the real settings service with a short debounce.
fn settings_writer(
    store: &SettingsStore,
    dir: &tempfile::TempDir,
    handle: &tokio::runtime::Handle,
) -> PaneWriter {
    PaneWriter::spawn_with(
        settings_write(service(store, dir)),
        handle,
        BTreeMap::new(),
        SHORT,
    )
}

fn state(size: u32, collapsed: bool) -> PaneState {
    PaneState { size, collapsed }
}

/// Polls `done` every 5 ms for up to 5 s (the writer is asynchronous).
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits until the store holds exactly `want`.
fn wait_for(store: &SettingsStore, want: &BTreeMap<String, PaneState>) {
    wait_until("the saved panes", || {
        store
            .load()
            .is_ok_and(|settings| pane_prefs(&settings) == *want)
    });
}

fn pending(writer: &PaneWriter) -> BTreeMap<String, PaneState> {
    lock(&writer.panes).pending.clone()
}

/// A fake settings sink: records every batch and fails the first `fail_first` writes.
#[derive(Clone, Default)]
pub(super) struct Recorder {
    batches: Arc<Mutex<Vec<BTreeMap<String, PaneState>>>>,
    fail_first: Arc<AtomicUsize>,
}

impl Recorder {
    fn failing_first(writes: usize) -> Self {
        let recorder = Self::default();
        recorder.fail_first.store(writes, Ordering::SeqCst);
        recorder
    }

    pub(super) fn write(&self) -> WriteBatch {
        let recorder = self.clone();
        Arc::new(move |batch| {
            let recorder = recorder.clone();
            Box::pin(async move {
                recorder.batches().push(batch);
                let failing = recorder
                    .fail_first
                    .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                    .is_ok();
                if failing {
                    Err("settings store unavailable".to_owned())
                } else {
                    Ok(())
                }
            })
        })
    }

    pub(super) fn batches(&self) -> MutexGuard<'_, Vec<BTreeMap<String, PaneState>>> {
        self.batches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn count(&self) -> usize {
        self.batches().len()
    }

    pub(super) fn wait_for_count(&self, want: usize) {
        wait_until("the fake writes", || self.count() >= want);
        assert_eq!(self.count(), want, "more writes than expected");
    }
}

#[test]
fn saved_panes_survive_a_restart() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SettingsStore::with_base_path(dir.path().to_path_buf());
    let rt = runtime();
    assert!(read_startup_prefs_from(&store).panes.is_empty());
    let writer = settings_writer(&store, &dir, rt.handle());
    assert_eq!(writer.get("library.detail"), None);

    writer.save("library.detail", state(300, false));
    writer.save("log", state(120, true));
    for size in [310, 320, 330] {
        writer.save("library.detail", state(size, false));
    }
    let want = BTreeMap::from([
        ("library.detail".to_owned(), state(330, false)),
        ("log".to_owned(), state(120, true)),
    ]);
    wait_for(&store, &want);
    assert_eq!(writer.get("library.detail"), Some(state(330, false)));

    // A new process reads the same values in Phase A.
    assert_eq!(read_startup_prefs_from(&store).panes, want);
}

#[test]
fn saves_before_the_task_runs_coalesce_into_one_batch_of_newest_values() {
    // A current-thread runtime runs the writer task only inside `block_on`.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let recorder = Recorder::default();
    let startup = BTreeMap::from([("kept".to_owned(), state(500, false))]);
    let writer = PaneWriter::spawn_with(recorder.write(), rt.handle(), startup, SHORT);
    for size in 1..=100 {
        writer.save("editor", state(size, size % 2 == 0));
        writer.save("log", state(1000 + size, false));
    }
    // One pending entry per pane, holding its newest value.
    let want = BTreeMap::from([
        ("editor".to_owned(), state(100, true)),
        ("log".to_owned(), state(1100, false)),
    ]);
    assert_eq!(pending(&writer), want);

    rt.block_on(async { tokio::time::sleep(SHORT * 4).await });
    assert_eq!(*recorder.batches(), vec![want]);
    assert!(pending(&writer).is_empty());
    // Startup-only panes stay in memory; nothing rewrote them.
    assert_eq!(writer.get("kept"), Some(state(500, false)));
}

#[test]
fn a_burst_of_saves_is_written_once_after_the_quiet_period() {
    let rt = runtime();
    let recorder = Recorder::default();
    let debounce = Duration::from_millis(250);
    let writer = PaneWriter::spawn_with(recorder.write(), rt.handle(), BTreeMap::new(), debounce);
    // A held arrow key: a committed step every 5 ms, each restarting the wait.
    let started = Instant::now();
    for size in 200..220 {
        writer.save("editor", state(size, false));
        std::thread::sleep(Duration::from_millis(5));
    }
    if started.elapsed() < debounce {
        assert_eq!(recorder.count(), 0, "no write while the key repeats");
    }
    recorder.wait_for_count(1);
    assert_eq!(
        recorder.batches()[0],
        BTreeMap::from([("editor".to_owned(), state(219, false))])
    );
    // Nothing else arrives.
    std::thread::sleep(debounce * 2);
    assert_eq!(recorder.count(), 1);
}

#[test]
fn dropping_the_last_writer_flushes_pending_saves_without_waiting() {
    let rt = runtime();
    let recorder = Recorder::default();
    // A debounce no test would wait out: the flush has to come from the drop.
    let writer = PaneWriter::spawn_with(
        recorder.write(),
        rt.handle(),
        BTreeMap::new(),
        Duration::from_secs(3600),
    );
    let clone = writer.clone();
    writer.save("editor", state(240, true));
    drop(writer);
    std::thread::sleep(SHORT);
    assert_eq!(recorder.count(), 0, "a live clone keeps the debounce");
    drop(clone);
    recorder.wait_for_count(1);
    assert_eq!(
        recorder.batches()[0],
        BTreeMap::from([("editor".to_owned(), state(240, true))])
    );
}

#[test]
fn flush_writes_a_save_still_inside_the_debounce_window() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SettingsStore::with_base_path(dir.path().to_path_buf());
    let rt = runtime();
    // A debounce no test would wait out: only the flush can write the save.
    let writer = PaneWriter::spawn_with(
        settings_write(service(&store, &dir)),
        rt.handle(),
        BTreeMap::new(),
        Duration::from_secs(3600),
    );
    writer.save("library.split", state(320, false));
    rt.block_on(writer.flush());
    let want = BTreeMap::from([("library.split".to_owned(), state(320, false))]);
    assert_eq!(pane_prefs(&store.load().expect("load")), want);
    assert!(pending(&writer).is_empty());

    // The writer keeps running after a flush: a later save is flushed too.
    writer.save("library.split", state(280, true));
    rt.block_on(writer.flush());
    let want = BTreeMap::from([("library.split".to_owned(), state(280, true))]);
    assert_eq!(pane_prefs(&store.load().expect("load")), want);
}

#[test]
fn a_flush_during_a_write_waits_for_the_write_that_covers_later_saves() {
    let rt = runtime();
    let batches = Arc::new(Mutex::new(Vec::new()));
    let began = Arc::new(tokio::sync::Semaphore::new(0));
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let write: WriteBatch = {
        let (batches, began, gate) = (batches.clone(), began.clone(), gate.clone());
        Arc::new(move |batch| {
            let (batches, began, gate) = (batches.clone(), began.clone(), gate.clone());
            Box::pin(async move {
                batches.lock().unwrap().push(batch);
                began.add_permits(1);
                gate.acquire().await.expect("gate").forget();
                Ok(())
            })
        })
    };
    let writer = PaneWriter::spawn_with(
        write,
        rt.handle(),
        BTreeMap::new(),
        Duration::from_secs(3600),
    );
    let wait_began = || rt.block_on(async { began.acquire().await.expect("began").forget() });

    writer.save("a", state(100, false));
    let first = rt.spawn(writer.flush());
    wait_began(); // batch {a} is being written
    writer.save("b", state(200, false));
    let second = rt.spawn(writer.flush());
    std::thread::sleep(SHORT);
    assert!(!first.is_finished() && !second.is_finished());

    gate.add_permits(1); // {a} lands
    rt.block_on(first).expect("first flush");
    wait_began(); // batch {b} is being written
    assert!(
        !second.is_finished(),
        "the write of {{a}} answered a flush made after b was saved"
    );

    gate.add_permits(1); // {b} lands
    rt.block_on(second).expect("second flush");
    assert_eq!(
        *batches.lock().unwrap(),
        [
            BTreeMap::from([("a".to_owned(), state(100, false))]),
            BTreeMap::from([("b".to_owned(), state(200, false))]),
        ]
    );
}

#[test]
fn flush_with_nothing_pending_resolves_without_writing() {
    let rt = runtime();
    let recorder = Recorder::default();
    let writer = PaneWriter::spawn_with(
        recorder.write(),
        rt.handle(),
        BTreeMap::new(),
        Duration::from_secs(3600),
    );
    rt.block_on(writer.flush());
    assert_eq!(recorder.count(), 0);
}

#[test]
fn a_failed_pane_write_is_logged_and_later_writes_still_run() {
    let rt = runtime();
    let recorder = Recorder::failing_first(1);
    let writer = PaneWriter::spawn_with(recorder.write(), rt.handle(), BTreeMap::new(), SHORT);

    writer.save("editor", state(240, false));
    recorder.wait_for_count(1);
    // The write failed; the session keeps the size.
    assert_eq!(writer.get("editor"), Some(state(240, false)));
    assert!(pending(&writer).is_empty(), "a failed batch is not retried");

    // The writer task survives the error and writes the next save.
    writer.save("editor", state(260, true));
    recorder.wait_for_count(2);
    assert_eq!(
        recorder.batches()[1],
        BTreeMap::from([("editor".to_owned(), state(260, true))])
    );
    assert_eq!(writer.get("editor"), Some(state(260, true)));
}

#[test]
fn a_real_settings_failure_keeps_the_session_value() {
    let dir = tempfile::tempdir().expect("tempdir");
    // A file where the config directory should be makes every write fail.
    let blocked = dir.path().join("blocked");
    std::fs::write(&blocked, b"").expect("block");
    let store = SettingsStore::with_base_path(blocked.join("config"));
    let rt = runtime();
    let writer = settings_writer(&store, &dir, rt.handle());
    writer.save("editor", state(240, false));
    wait_until("the batch to be taken", || pending(&writer).is_empty());
    std::thread::sleep(SHORT * 2);
    assert!(store.load().map_or(true, |s| s.ui.panes.is_empty()));
    assert_eq!(writer.get("editor"), Some(state(240, false)));
}

#[test]
fn invalid_pane_ids_apply_for_the_session_but_are_never_queued() {
    let rt = runtime();
    let recorder = Recorder::default();
    let writer = PaneWriter::spawn_with(recorder.write(), rt.handle(), BTreeMap::new(), SHORT);
    writer.save("Not Valid", state(200, false));
    assert_eq!(writer.get("Not Valid"), Some(state(200, false)));
    assert!(pending(&writer).is_empty());
    std::thread::sleep(SHORT * 3);
    assert_eq!(recorder.count(), 0);
}

#[test]
fn merging_updates_size_and_collapsed_only_and_keeps_unknown_entry_keys() {
    let mut entry = PanePrefs::new(100, false);
    entry.extra.insert("future".into(), "kept".into());
    let mut panes = BTreeMap::from([("editor".to_owned(), entry)]);
    let refused = merge_batch(
        &mut panes,
        BTreeMap::from([
            ("editor".to_owned(), state(300, true)),
            ("log".to_owned(), state(u32::MAX, false)),
        ]),
    );
    assert_eq!(refused, 0);
    let editor = &panes["editor"];
    assert_eq!((editor.size, editor.collapsed), (300, true));
    assert_eq!(editor.extra.get("future"), Some(&"kept".into()));
    assert_eq!(
        panes["log"],
        PanePrefs::new(clamp_pane_size(u32::MAX), false)
    );
}

#[test]
fn a_full_pane_map_refuses_new_ids_but_updates_saved_ones() {
    let mut panes: BTreeMap<String, PanePrefs> = (0..UI_PANES_MAX)
        .map(|n| (format!("pane-{n:03}"), PanePrefs::new(100, false)))
        .collect();
    let before: Vec<String> = panes.keys().cloned().collect();
    let refused = merge_batch(
        &mut panes,
        BTreeMap::from([
            // Sorts first: a cap applied after inserting would evict `pane-063` instead.
            ("aaa-new".to_owned(), state(400, false)),
            ("pane-005".to_owned(), state(250, true)),
        ]),
    );
    assert_eq!(refused, 1);
    assert_eq!(panes.keys().cloned().collect::<Vec<_>>(), before);
    assert_eq!(panes["pane-005"], PanePrefs::new(250, true));
}

#[test]
fn a_full_settings_file_keeps_its_panes_and_the_session_keeps_the_new_size() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SettingsStore::with_base_path(dir.path().to_path_buf());
    let mut settings = store.load().expect("load");
    settings.ui.panes = (0..UI_PANES_MAX)
        .map(|n| (format!("pane-{n:03}"), PanePrefs::new(100, false)))
        .collect();
    store.save(&settings).expect("seed");
    let want = pane_prefs(&store.load().expect("reload"));

    let rt = runtime();
    let writer = settings_writer(&store, &dir, rt.handle());
    writer.save("aaa-new", state(400, false));
    wait_until("the batch to be taken", || pending(&writer).is_empty());
    std::thread::sleep(SHORT * 3);
    assert_eq!(pane_prefs(&store.load().expect("load")), want);
    assert_eq!(writer.get("aaa-new"), Some(state(400, false)));
}

#[test]
fn a_write_keeps_keys_a_later_build_added_to_the_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SettingsStore::with_base_path(dir.path().to_path_buf());
    let mut settings = store.load().expect("load");
    let mut entry = PanePrefs::new(100, false);
    entry.extra.insert("pinned".into(), true.into());
    settings.ui.panes.insert("editor".into(), entry);
    store.save(&settings).expect("seed");

    let rt = runtime();
    let writer = settings_writer(&store, &dir, rt.handle());
    writer.save("editor", state(320, true));
    wait_for(
        &store,
        &BTreeMap::from([("editor".to_owned(), state(320, true))]),
    );
    let saved = &store.load().expect("load").ui.panes["editor"];
    assert_eq!(saved.extra.get("pinned"), Some(&true.into()));
}

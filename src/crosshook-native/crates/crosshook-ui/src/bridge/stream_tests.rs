//! Keyed streams on a real (headless) gpui window: re-rendering never starts
//! a duplicate stream, and every event reaches the view once.

use gpui::{
    div, px, size, AppContext as _, Context, IntoElement, Render, Task, TestAppContext, Window,
    WindowBounds, WindowOptions,
};
use tokio::sync::broadcast;

use super::call::{stream, EventSource};
use super::keyed::Keyed;
use super::streams::{job_subscription, JobOutcome, JobStream, JobUpdate, LogUpdate};

/// A test channel standing in for a job or session stream.
struct Channel(broadcast::Receiver<u32>);

impl EventSource for Channel {
    type Item = u32;

    async fn next(&mut self) -> Option<u32> {
        self.0.recv().await.ok()
    }
}

/// Re-syncs its streams on every render, the most aggressive pattern a
/// screen could use.
struct Streams {
    sender: broadcast::Sender<u32>,
    wanted: Vec<&'static str>,
    live: Keyed<&'static str, Task<()>>,
    received: Vec<(&'static str, u32)>,
    renders: usize,
}

impl Render for Streams {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let sender = self.sender.clone();
        self.live.sync(self.wanted.clone(), |&id| {
            Some(stream(
                cx,
                Channel(sender.subscribe()),
                move |view: &mut Self, value, _| {
                    view.received.push((id, value));
                },
            ))
        });
        div()
    }
}

#[gpui::test]
fn subscription_identity_is_stable_across_rerenders(cx: &mut TestAppContext) {
    let (sender, _) = broadcast::channel(16);
    let window = cx.update(|cx| {
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(gpui::Bounds {
                    origin: gpui::Point::default(),
                    size: size(px(320.), px(200.)),
                })),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| Streams {
                    sender: sender.clone(),
                    wanted: vec!["job-1"],
                    live: Keyed::default(),
                    received: Vec::new(),
                    renders: 0,
                })
            },
        )
        .expect("open window")
    });
    cx.run_until_parked();
    let view = window.root(cx).expect("root view");

    for _ in 0..5 {
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    let renders = view.read_with(cx, |view, _| view.renders);
    assert!(renders >= 5, "the view re-rendered ({renders})");
    assert_eq!(sender.receiver_count(), 1, "one stream despite re-renders");

    sender.send(7).expect("a live stream");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.received.clone()),
        [("job-1", 7)]
    );

    // Swapping the wanted id stops the old stream and starts the new one.
    view.update(cx, |view, cx| {
        view.wanted = vec!["job-2"];
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(sender.receiver_count(), 1);
    sender.send(8).expect("a live stream");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.received.clone()),
        [("job-1", 7), ("job-2", 8)]
    );
}

struct JobView {
    live: Keyed<String, Task<()>>,
    updates: Vec<JobUpdate>,
}

/// Handle-first with a real job: it runs to completion on a tokio worker
/// before the view first polls, and the view still receives every event,
/// `Finished` last, then drops the id so the `Keyed` entry does not outlive
/// the stream. (gpui's test scheduler rejects wakes from foreign threads, so
/// the job finishes first; production wakes are covered by the app run.)
#[gpui::test]
fn a_real_job_streams_every_event_handle_first(cx: &mut TestAppContext) {
    use crosshook_app::jobs::{JobProgress, JobSpec, Outcome};

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime");
    let app = crosshook_app::App::with_handle(runtime.handle().clone());
    let handle = app
        .jobs()
        .start(JobSpec::new("bridge-test"), |job| async move {
            job.log(vec!["hello".into()]);
            job.progress(JobProgress {
                current: 1,
                total: Some(1),
                message: None,
            });
            Outcome::Succeeded
        })
        .expect("job started");
    let job_id = handle.id().clone();
    for _ in 0..400 {
        if app.jobs().outcome(&job_id).expect("known job").is_some() {
            break;
        }
        #[allow(clippy::disallowed_methods)] // test thread waiting on a tokio worker
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let job = JobStream::from(handle);
    let id = job.id().to_owned();
    let view = cx.new(|cx| {
        let mut view = JobView {
            live: Keyed::default(),
            updates: Vec::new(),
        };
        view.live.ensure(id.clone(), || {
            job_subscription(cx, job, move |view: &mut JobView, update, _| {
                if matches!(update, JobUpdate::Finished(_)) {
                    view.live.remove(&id);
                }
                view.updates.push(update);
            })
        });
        view
    });
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.updates.clone()),
        [
            JobUpdate::Log(LogUpdate::Lines(vec!["hello".into()])),
            JobUpdate::Progress {
                current: 1,
                total: Some(1),
                message: None
            },
            JobUpdate::Finished(JobOutcome::Succeeded),
        ]
    );
    assert!(view.read_with(cx, |view, _| view.live.is_empty()));
}

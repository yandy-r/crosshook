//! Keyed streams on a real (headless) gpui window: re-rendering never starts
//! a duplicate stream, and every event reaches the view once.

use gpui::{
    div, px, size, AppContext as _, Context, IntoElement, Render, Task, TestAppContext, Window,
    WindowBounds, WindowOptions,
};
use tokio::sync::broadcast;

use super::call::{stream, EventSource};
use super::keyed::Keyed;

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

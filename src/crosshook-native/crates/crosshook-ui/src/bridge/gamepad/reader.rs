use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::thread;
use std::time::{Instant, SystemTime};

use gilrs::{EventType, Gilrs, GilrsBuilder};
use tokio::sync::mpsc;

use super::{
    normalize, start_failure, Device, EmptyReadBurst, GamepadDeviceId, PadEvent, SpawnError,
    TimedEvent, CHANNEL_CAPACITY, READER_THREAD,
};

#[derive(Clone)]
pub struct ReaderControl(Arc<UnixStream>);

impl ReaderControl {
    /// Requests a scan on the reader thread. If the socket is full, a scan is pending.
    pub fn rescan(&self) {
        let _ = (&*self.0).write(&[1]);
    }

    /// systemd-logind emits a single signal on wake, even when the window kept focus.
    /// Systems without logind still have focus-driven scanning and device notifications.
    pub async fn watch_resume(self) {
        if self.resume_signals().await.is_err() {
            tracing::debug!("system resume notifications unavailable; gamepads rescan on focus");
        }
    }

    async fn resume_signals(&self) -> ashpd::zbus::Result<()> {
        use ashpd::zbus::{proxy::CacheProperties, Connection, Proxy};
        use futures_util::StreamExt;

        let connection = Connection::system().await?;
        let manager: Proxy<'_> = ashpd::zbus::proxy::Builder::new(&connection)
            .destination("org.freedesktop.login1")?
            .path("/org/freedesktop/login1")?
            .interface("org.freedesktop.login1.Manager")?
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let mut sleep = manager.receive_signal("PrepareForSleep").await?;
        while let Some(signal) = sleep.next().await {
            if matches!(signal.body().deserialize::<bool>(), Ok(false)) {
                // The blocking reader clears the hold and rescans the devices.
                let _ = (&*self.0).write(&[2]);
            }
        }
        Ok(())
    }
}

pub fn start() -> Result<(mpsc::Receiver<TimedEvent>, ReaderControl), SpawnError> {
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let (control, requests) = UnixStream::pair()?;
    control.set_nonblocking(true)?;
    requests.set_nonblocking(true)?;
    thread::Builder::new()
        .name(READER_THREAD.to_owned())
        .spawn(move || read(tx, requests))?;
    Ok((rx, ReaderControl(Arc::new(control))))
}

fn read(tx: mpsc::Sender<TimedEvent>, mut requests: UnixStream) {
    let mut gilrs = match GilrsBuilder::new().with_force_feedback(false).build() {
        Ok(gilrs) => gilrs,
        Err(error) => {
            tracing::info!(
                category = start_failure(&error),
                "gamepad input unavailable; keyboard navigation is available"
            );
            send(&tx, PadEvent::Unavailable, Instant::now());
            return;
        }
    };

    // Snapshot initially and after each topology change. Initial absence is expected,
    // and both the udev and inotify backends can still deliver a later connection.
    if gilrs.gamepads().next().is_none() {
        tracing::info!("no accessible gamepads; keyboard navigation is available");
    }
    if !send_inventory(&tx, &gilrs) {
        return;
    }

    let mut burst = EmptyReadBurst::default();
    loop {
        let mut ready = [
            libc::pollfd {
                fd: requests.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: gilrs.readiness().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let started = Instant::now();
        // Both descriptors are owned on this thread and live for the full wait. A
        // negative timeout blocks indefinitely. The focus socket also wakes on drop.
        let result = unsafe { libc::poll(ready.as_mut_ptr(), ready.len() as libc::nfds_t, -1) };
        if result < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        }
        if ready[0].revents & libc::POLLHUP != 0 || tx.is_closed() {
            return;
        }
        if result < 0
            || ready
                .iter()
                .any(|fd| fd.revents & (libc::POLLERR | libc::POLLNVAL) != 0)
        {
            break;
        }
        let scan = if ready[0].revents & libc::POLLIN != 0 {
            consume_requests(&mut requests)
        } else {
            ScanRequest::None
        };
        let rescan = scan != ScanRequest::None;
        if rescan {
            if scan == ScanRequest::Resume && !send(&tx, PadEvent::Resumed, Instant::now()) {
                return;
            }
            gilrs.rescan();
        }

        let mut read_event = false;
        // Drain gilrs's internal filter queue as well as the kernel events. A full
        // channel keeps the order intact, including the press and its release.
        while let Some(event) = gilrs.next_event() {
            read_event = true;
            let device = GamepadDeviceId::from(usize::from(event.id));
            let at = event_time(event.time);
            if let Some(pad) = normalize(device, &event.event) {
                if !send(&tx, pad, at) {
                    return;
                }
            }
            if matches!(event.event, EventType::Connected | EventType::Disconnected)
                && !send_inventory(&tx, &gilrs)
            {
                return;
            }
        }
        if rescan && !send_inventory(&tx, &gilrs) {
            return;
        }
        if read_event || rescan {
            burst.reset();
        } else if burst.push(started.elapsed()) {
            break;
        }
    }

    tracing::info!("gamepad reader stopped; keyboard navigation is available");
    send(&tx, PadEvent::Unavailable, Instant::now());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ScanRequest {
    None,
    Focus,
    Resume,
}

fn consume_requests(requests: &mut UnixStream) -> ScanRequest {
    let mut buffer = [0; 64];
    let mut pending = ScanRequest::None;
    loop {
        match requests.read(&mut buffer) {
            Ok(0) => return pending,
            Ok(n) => {
                let latest = if buffer[..n].contains(&2) {
                    ScanRequest::Resume
                } else {
                    ScanRequest::Focus
                };
                pending = pending.max(latest);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return pending,
        }
    }
}

fn send_inventory(tx: &mpsc::Sender<TimedEvent>, gilrs: &Gilrs) -> bool {
    let devices = gilrs.gamepads().map(|(id, pad)| {
        let device = Device::classify(
            pad.vendor_id(),
            pad.product_id(),
            &[pad.os_name(), pad.name()],
        );
        (GamepadDeviceId::from(usize::from(id)), device)
    });
    send(tx, PadEvent::Devices(devices.collect()), Instant::now())
}

fn send(tx: &mpsc::Sender<TimedEvent>, event: PadEvent, at: Instant) -> bool {
    tx.blocking_send(TimedEvent { event, at }).is_ok()
}

fn event_time(time: SystemTime) -> Instant {
    let now = Instant::now();
    SystemTime::now()
        .duration_since(time)
        .ok()
        .and_then(|age| now.checked_sub(age))
        .unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resume_request_wins_when_focus_and_resume_are_queued() {
        let (mut writer, mut reader) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        assert_eq!(consume_requests(&mut reader), ScanRequest::None);
        writer.write_all(&[1]).unwrap();
        assert_eq!(consume_requests(&mut reader), ScanRequest::Focus);
        writer.write_all(&[1, 2, 1]).unwrap();
        assert_eq!(consume_requests(&mut reader), ScanRequest::Resume);
        assert_eq!(consume_requests(&mut reader), ScanRequest::None);
    }
}

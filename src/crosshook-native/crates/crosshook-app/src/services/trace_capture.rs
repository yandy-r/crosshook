//! Test-only `tracing` subscriber that captures what is logged on a thread.

use std::fmt::Write;
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

/// Records span names and fields, and each event as `LEVEL field=value;...`.
#[derive(Clone, Default)]
pub(crate) struct TraceCapture(pub Arc<Mutex<String>>);

struct Fields<'a>(&'a mut String);
impl Visit for Fields<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        write!(self.0, "{}={value:?};", field.name()).unwrap();
    }
}

impl Subscriber for TraceCapture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, attrs: &Attributes<'_>) -> Id {
        let mut output = self.0.lock().unwrap();
        output.push_str(attrs.metadata().name());
        attrs.record(&mut Fields(&mut output));
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, record: &Record<'_>) {
        record.record(&mut Fields(&mut self.0.lock().unwrap()));
    }
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut output = self.0.lock().unwrap();
        write!(output, "\n{} ", event.metadata().level()).unwrap();
        event.record(&mut Fields(&mut output));
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

//! The live-region model behind [`super::Announcer`], toolkit-free: which message each region
//! shows, de-duplication, rate limiting and expiry.
//!
//! Each region (polite, assertive) shows at most one message. A message shown gets a new sequence
//! number, which becomes the id of its node, so a screen reader sees an added node and speaks it,
//! even when the text repeats an older message.
//!
//! - **De-duplication.** The text a region shows or holds is not announced again within
//!   [`LiveConfig::dedup_window`] of being shown: a toast re-raised by every retry speaks once.
//! - **Rate limiting.** A region shows at most one message per [`LiveConfig::min_interval`]. A
//!   message that comes sooner waits; a later one replaces it, so a burst speaks its first and
//!   its last message and nothing in between.
//! - **Region gap.** A message is not shown within [`LiveConfig::region_gap`] of the other
//!   region's last message; it waits instead. Orca drops a second announcement from one
//!   application that arrives within 100 ms of the first, so an alert raised right after a
//!   status (an import's failures after "Importing…") would otherwise never be spoken. When both
//!   regions have a message waiting, the assertive one is shown first.
//! - **Expiry.** A shown message is removed after [`LiveConfig::clear_after`], so a stale line is
//!   not left for a screen reader's review mode. Removing a node is never spoken.
//!
//! Time is passed in, so the model is deterministic; the gpui layer runs one timer for
//! [`LiveRegions::next_deadline`] and no timer while idle.

use std::time::{Duration, Instant};

use crate::overlay::Politeness;
use crate::text::one_line;

/// The longest message a region shows, in characters. Longer text is cut.
pub const MAX_MESSAGE_CHARS: usize = 300;

/// The model's timing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveConfig {
    /// How long a shown text is not repeated.
    pub dedup_window: Duration,
    /// The minimum time between two messages shown in one region.
    pub min_interval: Duration,
    /// The minimum time between two messages shown in different regions.
    pub region_gap: Duration,
    /// How long a shown message stays in the tree.
    pub clear_after: Duration,
}

impl Default for LiveConfig {
    fn default() -> Self {
        Self {
            dedup_window: Duration::from_millis(2_000),
            min_interval: Duration::from_millis(500),
            region_gap: Duration::from_millis(150),
            clear_after: Duration::from_secs(10),
        }
    }
}

/// A message a region shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveMessage {
    /// Unique across both regions; the id of the message's node.
    pub seq: u64,
    pub text: String,
}

/// What [`LiveRegions::announce`] did with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The region shows it now.
    Shown,
    /// It waits for the region's interval, replacing any message already waiting.
    Queued,
    /// The region showed or holds the same text too recently.
    Duplicate,
    /// Nothing was left after sanitizing.
    Empty,
}

#[derive(Debug, Default)]
struct Region {
    current: Option<LiveMessage>,
    shown_at: Option<Instant>,
    pending: Option<String>,
}

impl Region {
    fn repeats(&self, text: &str, now: Instant, window: Duration) -> bool {
        if self.pending.as_deref() == Some(text) {
            return true;
        }
        match (&self.current, self.shown_at) {
            (Some(current), Some(at)) => current.text == text && now < at + window,
            _ => false,
        }
    }

    fn free_at(&self, interval: Duration) -> Option<Instant> {
        self.shown_at.map(|at| at + interval)
    }
}

fn other(politeness: Politeness) -> Politeness {
    match politeness {
        Politeness::Polite => Politeness::Assertive,
        Politeness::Assertive => Politeness::Polite,
    }
}

/// The two live regions of one window.
#[derive(Debug)]
pub struct LiveRegions {
    config: LiveConfig,
    polite: Region,
    assertive: Region,
    next_seq: u64,
}

impl Default for LiveRegions {
    fn default() -> Self {
        Self::new(LiveConfig::default())
    }
}

impl LiveRegions {
    pub fn new(config: LiveConfig) -> Self {
        Self {
            config,
            polite: Region::default(),
            assertive: Region::default(),
            next_seq: 0,
        }
    }

    fn region(&self, politeness: Politeness) -> &Region {
        match politeness {
            Politeness::Polite => &self.polite,
            Politeness::Assertive => &self.assertive,
        }
    }

    fn region_mut(&mut self, politeness: Politeness) -> &mut Region {
        match politeness {
            Politeness::Polite => &mut self.polite,
            Politeness::Assertive => &mut self.assertive,
        }
    }

    /// When `politeness`'s region may next show a message: its own interval after its last
    /// message and the region gap after the other region's last message. `None` when neither
    /// region has shown anything.
    fn ready_at(&self, politeness: Politeness) -> Option<Instant> {
        let own = self.region(politeness).free_at(self.config.min_interval);
        let gap = self
            .region(other(politeness))
            .free_at(self.config.region_gap);
        own.max(gap)
    }

    /// The sequence numbers of the messages both regions show, to tell whether a call changed
    /// what is drawn.
    pub fn shown(&self) -> (Option<u64>, Option<u64>) {
        (
            self.polite.current.as_ref().map(|m| m.seq),
            self.assertive.current.as_ref().map(|m| m.seq),
        )
    }

    /// The message `politeness`'s region shows.
    pub fn current(&self, politeness: Politeness) -> Option<&LiveMessage> {
        self.region(politeness).current.as_ref()
    }

    /// Announces `raw`, made one-line and cut to [`MAX_MESSAGE_CHARS`].
    pub fn announce(&mut self, raw: &str, politeness: Politeness, now: Instant) -> Outcome {
        let text = one_line(raw, MAX_MESSAGE_CHARS);
        if text.is_empty() {
            return Outcome::Empty;
        }
        self.advance(now);
        let config = self.config;
        let ready_at = self.ready_at(politeness);
        let region = self.region_mut(politeness);
        if region.repeats(&text, now, config.dedup_window) {
            // Back to what the region already shows: a message still waiting is stale now.
            if region.pending.as_deref() != Some(text.as_str()) {
                region.pending = None;
            }
            return Outcome::Duplicate;
        }
        let ready = ready_at.is_none_or(|free| now >= free);
        if ready {
            self.show(politeness, text, now);
            Outcome::Shown
        } else {
            self.region_mut(politeness).pending = Some(text);
            Outcome::Queued
        }
    }

    fn show(&mut self, politeness: Politeness, text: String, now: Instant) {
        let seq = self.next_seq;
        self.next_seq += 1;
        let region = self.region_mut(politeness);
        region.current = Some(LiveMessage { seq, text });
        region.shown_at = Some(now);
        region.pending = None;
    }

    /// Shows waiting messages whose interval has passed and removes expired ones. Returns
    /// whether either region changed.
    pub fn advance(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for politeness in [Politeness::Assertive, Politeness::Polite] {
            let config = self.config;
            let ready_at = self.ready_at(politeness);
            let region = self.region_mut(politeness);
            if region.pending.is_some() && ready_at.is_none_or(|free| now >= free) {
                let text = region.pending.take().unwrap_or_default();
                self.show(politeness, text, now);
                changed = true;
                continue;
            }
            let region = self.region_mut(politeness);
            let expired = region
                .shown_at
                .is_some_and(|at| now >= at + config.clear_after);
            if region.current.is_some() && expired {
                region.current = None;
                changed = true;
            }
        }
        changed
    }

    /// When [`Self::advance`] next has work: a waiting message to show or a message to remove.
    /// `None` when both regions are idle, so no timer runs.
    pub fn next_deadline(&self) -> Option<Instant> {
        [Politeness::Polite, Politeness::Assertive]
            .into_iter()
            .filter_map(|politeness| {
                let region = self.region(politeness);
                if region.pending.is_some() {
                    // A region that never showed anything can wait for the other's gap.
                    return self.ready_at(politeness);
                }
                let at = region.shown_at?;
                region
                    .current
                    .as_ref()
                    .map(|_| at + self.config.clear_after)
            })
            .min()
    }
}

#[cfg(test)]
mod tests;

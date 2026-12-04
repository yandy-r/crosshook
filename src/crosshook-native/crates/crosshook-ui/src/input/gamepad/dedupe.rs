//! Runtime-only ownership and deduplication for normalized controller input.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::devices::{Device, DeviceClass, VALVE};
use super::{GamepadDeviceId as Id, GamepadIntent};

/// Identical actions from distinct devices in this window coalesce. Matching button
/// edges from a virtual and physical pad also identify a Steam Input mirror.
const COALESCE: Duration = Duration::from_millis(40);
/// A different pad needs deliberate input after this much inactivity to take over.
const TAKEOVER_IDLE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Dedupe {
    devices: HashMap<Id, Device>,
    mirrors: HashMap<Id, (Id, Instant)>,
    buttons: HashMap<(Id, GamepadIntent), Instant>,
    emitted: HashMap<GamepadIntent, (Id, Instant)>,
    active: Option<(Id, Instant)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Decision {
    /// Feed the event into the direction/repeat state of the active device.
    pub track: bool,
    /// Dispatch its logical action now.
    pub emit: bool,
}

impl Dedupe {
    pub fn active(&self) -> Option<Id> {
        self.active.map(|(id, _)| id)
    }

    pub fn devices(&self) -> impl Iterator<Item = (Id, Device)> + '_ {
        self.devices.iter().map(|(&id, &device)| (id, device))
    }

    pub fn active_device(&self) -> Option<Device> {
        let active = self.active()?;
        self.mirrors
            .iter()
            .filter(|(_, (virtual_pad, _))| *virtual_pad == active)
            .max_by_key(|(physical, (_, time))| (*time, physical.0))
            .and_then(|(physical, _)| self.devices.get(physical))
            .or_else(|| self.devices.get(&active))
            .copied()
    }

    pub fn inventory(&mut self, devices: Vec<(Id, Device)>) {
        let devices: HashMap<_, _> = devices.into_iter().collect();
        let unchanged = |id: &Id| {
            devices
                .get(id)
                .is_some_and(|d| self.devices.get(id) == Some(d))
        };
        if self.active().is_some_and(|id| !unchanged(&id)) {
            self.active = None;
        }
        self.buttons.retain(|(id, _), _| unchanged(id));
        self.mirrors
            .retain(|physical, (virtual_pad, _)| unchanged(physical) && unchanged(virtual_pad));
        self.devices = devices;
        if self.active().is_some_and(|id| self.suppressed(id)) {
            self.active = None;
        }
    }

    pub fn disconnect(&mut self, id: Id) {
        self.devices.remove(&id);
        self.mirrors
            .retain(|physical, (virtual_pad, _)| *physical != id && *virtual_pad != id);
        self.buttons.retain(|(device, _), _| *device != id);
        if self.active() == Some(id) {
            self.active = None;
        }
    }

    pub fn suppressed(&self, id: Id) -> bool {
        self.mirrors.contains_key(&id)
            || self.devices.get(&id).is_some_and(|device| {
                device.class != DeviceClass::SteamVirtual
                    && device.vendor == Some(VALVE)
                    && self
                        .devices
                        .values()
                        .any(|d| d.class == DeviceClass::SteamVirtual)
            })
    }

    fn is_virtual(&self, id: Id) -> bool {
        self.devices
            .get(&id)
            .is_some_and(|d| d.class == DeviceClass::SteamVirtual)
    }

    fn observe_button(&mut self, id: Id, intent: GamepadIntent, now: Instant) {
        let is_virtual = self.is_virtual(id);
        // No identity information means we have no evidence that this is a physical device.
        if !self.devices.contains_key(&id) {
            return;
        }
        let pair = self
            .buttons
            .iter()
            .filter(|((other, action), at)| {
                *action == intent && self.is_virtual(*other) != is_virtual && close(now, **at)
            })
            .min_by_key(|((other, _), at)| (distance(now, **at), other.0))
            .map(|(&(other, _), _)| other);
        self.buttons.insert((id, intent), now);
        if let Some(other) = pair {
            let (physical, virtual_pad) = if is_virtual { (other, id) } else { (id, other) };
            // Reserve each virtual action for one physical match. Two external pads
            // pressed near the same virtual edge must not both become mirrors.
            self.buttons.remove(&(other, intent));
            self.buttons.remove(&(id, intent));
            self.mirrors.insert(physical, (virtual_pad, now));
        }
    }

    /// Applies a candidate before the direction state commits it. Release and neutral
    /// events from the current device can still clear a held direction.
    pub fn input(
        &mut self,
        id: Id,
        action: Option<GamepadIntent>,
        button_press: bool,
        held: bool,
        now: Instant,
    ) -> Decision {
        let active_before = self.active();
        if let Some(action) = action.filter(|_| button_press || self.is_virtual(id)) {
            self.observe_button(id, action, now);
        }

        if active_before.is_some_and(|active| self.suppressed(active)) {
            self.active = None;
        }
        if self.suppressed(id) {
            // The virtual edge may have arrived first and been rejected by this same
            // physical pad's active lock. Preserve that edge exactly once.
            let emit = active_before == Some(id)
                && action.is_some_and(|action| self.coalesce(id, action, now));
            return Decision { track: false, emit };
        }

        if self.active() != Some(id) {
            let may_take_over = self.active.is_none_or(|(_, last)| {
                !held && now.saturating_duration_since(last) >= TAKEOVER_IDLE
            });
            if action.is_none() || !may_take_over {
                return Decision {
                    track: false,
                    emit: false,
                };
            }
        }
        if action.is_some() || held {
            let time = self
                .active
                .filter(|(active, _)| *active == id)
                .map_or(now, |(_, last)| last.max(now));
            self.active = Some((id, time));
        }
        Decision {
            track: true,
            emit: action.is_some_and(|action| self.coalesce(id, action, now)),
        }
    }

    fn coalesce(&mut self, id: Id, action: GamepadIntent, now: Instant) -> bool {
        if self
            .emitted
            .get(&action)
            .is_some_and(|&(other, last)| other != id && close(now, last))
        {
            return false;
        }
        self.emitted.insert(action, (id, now));
        true
    }

    pub fn reset_activity(&mut self) {
        self.active = None;
        self.buttons.clear();
        self.emitted.clear();
    }
}

fn close(a: Instant, b: Instant) -> bool {
    distance(a, b) <= COALESCE
}

fn distance(a: Instant, b: Instant) -> Duration {
    a.max(b).duration_since(a.min(b))
}

#[cfg(test)]
mod tests;

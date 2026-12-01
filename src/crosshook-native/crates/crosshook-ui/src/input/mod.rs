//! Controller input for the native shell (YAN-839).
//!
//! The bridge reader (`crate::bridge::gamepad`) owns the device; this module turns its owned
//! events into navigation intents. The direction, hysteresis and repeat model is pure and
//! clock-explicit (`gamepad::state`); the [`gamepad::Gamepad`] entity is the gpui-facing
//! source a view subscribes to.

pub mod gamepad;

//! The gamescope panel's pure rules (M3-02): the record it edits
//! (`launch.gamescope`, and later `launch.trainer_gamescope`, without their
//! unknown TOML keys), the edits its controls make with Classic's coupling
//! (the resolution presets, fullscreen and borderless excluding each other,
//! a non-FSR filter clearing the sharpness) and the session warning and
//! disabled-body predicates. The fields are in [`fields`].
//!
//! Parity oracle: React `GamescopeConfigPanel.tsx` and
//! `GamescopeTabContent.tsx`. The Trainer gamescope panel reuses the same
//! record, rules and copy. All state is runtime-only.

#[cfg(feature = "app")]
mod app;
pub mod fields;
#[cfg(test)]
mod tests;

pub use fields::{
    extra_args_text, match_resolution_preset, parse_extra_args, resolution_preset, GamescopeFilter,
    GamescopeFlag, GamescopeNumber, GamescopeText, ResolutionPreset, ResolutionTarget,
    RESOLUTION_PRESETS, SHARPNESS_INVALID, WHOLE_NUMBER_INVALID,
};

use super::capability::CapabilityGate;

/// The section's eyebrow (Classic `DashboardPanelSection`).
pub const EYEBROW: &str = "Gamescope";
/// The section's title.
pub const TITLE: &str = "Gamescope Configuration";
/// The enable checkbox's label.
pub const ENABLE_LABEL: &str = "Enable gamescope compositor wrapper";
/// The capability the panel gates on.
pub const CAPABILITY_ID: &str = "gamescope";
/// The warning shown inside a gamescope session while the config is on.
pub const SESSION_WARNING: &str = "Running inside an existing gamescope session. Gamescope will be auto-skipped at launch unless \u{201c}Allow nested\u{201d} is enabled below.";
/// The settings body's title (a collapsible section in Classic).
pub const SETTINGS_SECTION: &str = "Gamescope Settings";
/// The resolution section's title.
pub const RESOLUTION_SECTION: &str = "Resolution";
/// The resolution preset selects' first option (no preset matches).
pub const CUSTOM: &str = "Custom";
/// The sign between a width and a height.
pub const TIMES: &str = "\u{d7}";
/// The performance section's title.
pub const PERFORMANCE_SECTION: &str = "Performance";
/// The upscale filter select's label.
pub const FILTER_LABEL: &str = "Upscale Filter";
/// The upscale filter select's first option (no filter).
pub const FILTER_NONE: &str = "None";
/// The note after the sharpness label while the filter is not FSR.
pub const SHARPNESS_FSR_ONLY: &str = "(FSR filter only)";
/// The sharpness field's help.
pub const SHARPNESS_HELP: &str = "Higher values produce a sharper image. Range 0-20.";
/// The display flags section's title.
pub const DISPLAY_FLAGS_SECTION: &str = "Display Flags";
/// The HDR section's title.
pub const HDR_SECTION: &str = "HDR";
/// The advanced section's title (a collapsible section in Classic).
pub const ADVANCED_SECTION: &str = "Advanced";
/// The help under "Allow nested sessions".
pub const NESTED_HELP: &str =
    "Launch gamescope even when already inside a gamescope session (e.g. Steam Deck Game Mode).";
/// The extra arguments field's label.
pub const EXTRA_ARGS_LABEL: &str = "Extra arguments";
/// The extra arguments field's placeholder.
pub const EXTRA_ARGS_PLACEHOLDER: &str = "e.g. --hdr-itm-enable --expose-wayland";
/// The extra arguments field's help.
pub const EXTRA_ARGS_HELP: &str = "Space-separated extra CLI flags passed directly to gamescope.";

/// `launch.gamescope` as the panel holds it (core `GamescopeConfig` without
/// its unknown keys, which stay with the backend profile).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GamescopeRecord {
    /// "Enable gamescope compositor wrapper".
    pub enabled: bool,
    /// `internal_width`; `None` is auto.
    pub internal_width: Option<u32>,
    /// `internal_height`; `None` is auto.
    pub internal_height: Option<u32>,
    /// `output_width`; `None` is auto.
    pub output_width: Option<u32>,
    /// `output_height`; `None` is auto.
    pub output_height: Option<u32>,
    /// `frame_rate_limit`; `None` is unlimited.
    pub frame_rate_limit: Option<u32>,
    /// `fsr_sharpness` (0-20).
    pub fsr_sharpness: Option<u8>,
    /// `upscale_filter`; `None` is no filter.
    pub upscale_filter: Option<GamescopeFilter>,
    /// `fullscreen` (`-f`).
    pub fullscreen: bool,
    /// `borderless` (`-b`).
    pub borderless: bool,
    /// `grab_cursor`.
    pub grab_cursor: bool,
    /// `force_grab_cursor`.
    pub force_grab_cursor: bool,
    /// `hdr_enabled`.
    pub hdr_enabled: bool,
    /// `allow_nested`.
    pub allow_nested: bool,
    /// `extra_args`, passed verbatim to gamescope.
    pub extra_args: Vec<String>,
}

/// What one control of the panel asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GamescopeEdit {
    /// The enable checkbox.
    Enabled(bool),
    /// A resolution preset select: its value (`""` is "Custom").
    ResolutionPreset(ResolutionTarget, String),
    /// A text field's new text.
    Text(GamescopeText, String),
    /// The upscale filter select.
    Filter(Option<GamescopeFilter>),
    /// A check box.
    Flag(GamescopeFlag, bool),
}

impl GamescopeRecord {
    /// `target`'s width and height.
    #[must_use]
    pub fn resolution(&self, target: ResolutionTarget) -> (Option<u32>, Option<u32>) {
        (self.number(target.width()), self.number(target.height()))
    }

    /// The preset `target` shows; none is "Custom".
    #[must_use]
    pub fn resolution_preset(&self, target: ResolutionTarget) -> Option<&'static ResolutionPreset> {
        let (width, height) = self.resolution(target);
        match_resolution_preset(width, height)
    }

    /// The record with `target` set from the preset select's `value`: a
    /// preset's size, or both cleared for "Custom" (Classic's `onValueChange`).
    #[must_use]
    pub fn with_resolution_preset(&self, target: ResolutionTarget, value: &str) -> Self {
        let preset = resolution_preset(value);
        self.with_number(target.width(), preset.map(|p| p.width))
            .with_number(target.height(), preset.map(|p| p.height))
    }

    /// `field`'s value.
    #[must_use]
    pub fn number(&self, field: GamescopeNumber) -> Option<u32> {
        match field {
            GamescopeNumber::InternalWidth => self.internal_width,
            GamescopeNumber::InternalHeight => self.internal_height,
            GamescopeNumber::OutputWidth => self.output_width,
            GamescopeNumber::OutputHeight => self.output_height,
            GamescopeNumber::FrameRateLimit => self.frame_rate_limit,
            GamescopeNumber::FsrSharpness => self.fsr_sharpness.map(u32::from),
        }
    }

    /// The record with `field` set to `value` (a sharpness past `u8` is
    /// clamped; [`GamescopeNumber::parse`] never yields one).
    #[must_use]
    pub fn with_number(&self, field: GamescopeNumber, value: Option<u32>) -> Self {
        let mut next = self.clone();
        match field {
            GamescopeNumber::InternalWidth => next.internal_width = value,
            GamescopeNumber::InternalHeight => next.internal_height = value,
            GamescopeNumber::OutputWidth => next.output_width = value,
            GamescopeNumber::OutputHeight => next.output_height = value,
            GamescopeNumber::FrameRateLimit => next.frame_rate_limit = value,
            GamescopeNumber::FsrSharpness => {
                next.fsr_sharpness = value.map(|v| u8::try_from(v).unwrap_or(u8::MAX));
            }
        }
        next
    }

    /// Whether `flag` is checked.
    #[must_use]
    pub fn flag(&self, flag: GamescopeFlag) -> bool {
        match flag {
            GamescopeFlag::Fullscreen => self.fullscreen,
            GamescopeFlag::Borderless => self.borderless,
            GamescopeFlag::GrabCursor => self.grab_cursor,
            GamescopeFlag::ForceGrabCursor => self.force_grab_cursor,
            GamescopeFlag::Hdr => self.hdr_enabled,
            GamescopeFlag::AllowNested => self.allow_nested,
        }
    }

    /// The record with `flag` set to `on`. Checking Fullscreen clears
    /// Borderless and the other way round; unchecking clears nothing.
    #[must_use]
    pub fn with_flag(&self, flag: GamescopeFlag, on: bool) -> Self {
        let mut next = self.clone();
        match flag {
            GamescopeFlag::Fullscreen => {
                next.fullscreen = on;
                next.borderless = !on && self.borderless;
            }
            GamescopeFlag::Borderless => {
                next.borderless = on;
                next.fullscreen = !on && self.fullscreen;
            }
            GamescopeFlag::GrabCursor => next.grab_cursor = on,
            GamescopeFlag::ForceGrabCursor => next.force_grab_cursor = on,
            GamescopeFlag::Hdr => next.hdr_enabled = on,
            GamescopeFlag::AllowNested => next.allow_nested = on,
        }
        next
    }

    /// The record with `filter`; any filter but FSR clears the sharpness,
    /// FSR keeps it.
    #[must_use]
    pub fn with_filter(&self, filter: Option<GamescopeFilter>) -> Self {
        Self {
            upscale_filter: filter,
            fsr_sharpness: if filter == Some(GamescopeFilter::Fsr) {
                self.fsr_sharpness
            } else {
                None
            },
            ..self.clone()
        }
    }

    /// Whether the FSR filter is chosen (the sharpness applies).
    #[must_use]
    pub fn is_fsr(&self) -> bool {
        self.upscale_filter == Some(GamescopeFilter::Fsr)
    }

    /// `field`'s text as the record shows it.
    #[must_use]
    pub fn text(&self, field: GamescopeText) -> String {
        match field {
            GamescopeText::Number(number) => self
                .number(number)
                .map(|value| value.to_string())
                .unwrap_or_default(),
            GamescopeText::ExtraArgs => extra_args_text(&self.extra_args),
        }
    }

    /// The record with `field` set from `text`.
    ///
    /// # Errors
    /// The field error when `text` is not a valid number for a number field.
    pub fn with_text(&self, field: GamescopeText, text: &str) -> Result<Self, &'static str> {
        match field {
            GamescopeText::Number(number) => Ok(self.with_number(number, number.parse(text)?)),
            GamescopeText::ExtraArgs => Ok(Self {
                extra_args: parse_extra_args(text),
                ..self.clone()
            }),
        }
    }

    /// The record after `edit`.
    ///
    /// # Errors
    /// The field error of a [`GamescopeEdit::Text`] that does not parse.
    pub fn apply(&self, edit: &GamescopeEdit) -> Result<Self, &'static str> {
        Ok(match edit {
            GamescopeEdit::Enabled(enabled) => Self {
                enabled: *enabled,
                ..self.clone()
            },
            GamescopeEdit::ResolutionPreset(target, value) => {
                self.with_resolution_preset(*target, value)
            }
            GamescopeEdit::Text(field, text) => self.with_text(*field, text)?,
            GamescopeEdit::Filter(filter) => self.with_filter(*filter),
            GamescopeEdit::Flag(flag, on) => self.with_flag(*flag, *on),
        })
    }

    /// Whether the body's controls are disabled: the config is off or the
    /// host lacks gamescope.
    #[must_use]
    pub fn body_disabled(&self, gate: &CapabilityGate) -> bool {
        !self.enabled || gate.unavailable
    }

    /// Whether the sharpness field is disabled: the body is, or the filter is
    /// not FSR.
    #[must_use]
    pub fn sharpness_disabled(&self, gate: &CapabilityGate) -> bool {
        self.body_disabled(gate) || !self.is_fsr()
    }

    /// Whether the control behind `edit` takes it: the enable checkbox
    /// always, the sharpness while it is enabled, the rest while the body is.
    #[must_use]
    pub fn accepts(&self, edit: &GamescopeEdit, gate: &CapabilityGate) -> bool {
        match edit {
            GamescopeEdit::Enabled(_) => true,
            GamescopeEdit::Text(GamescopeText::Number(GamescopeNumber::FsrSharpness), _) => {
                !self.sharpness_disabled(gate)
            }
            _ => !self.body_disabled(gate),
        }
    }

    /// The session warning: inside a gamescope session with the config on.
    #[must_use]
    pub fn session_warning(&self, inside_session: bool) -> Option<&'static str> {
        (inside_session && self.enabled).then_some(SESSION_WARNING)
    }
}

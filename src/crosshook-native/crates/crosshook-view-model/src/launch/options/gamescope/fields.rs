//! The gamescope panel's fields: the upscale filters, the resolution targets
//! and presets, the check box flags, the number fields with their text rules
//! and the extra arguments' split.
//!
//! Parity oracle: React `GamescopeConfigPanel.tsx` (`RESOLUTION_PRESETS`,
//! `UPSCALE_FILTER_OPTIONS`, `CheckboxFlag`, `parseOptionalInt` and the extra
//! arguments' `onChange`).

/// The number field error for a width, height or frame rate limit.
pub const WHOLE_NUMBER_INVALID: &str = "Enter a whole number of 1 or more.";
/// The number field error for the FSR sharpness.
pub const SHARPNESS_INVALID: &str = "Enter a whole number from 0 to 20.";
/// The highest FSR sharpness.
pub const SHARPNESS_MAX: u32 = 20;

/// An upscale filter (core `GamescopeFilter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamescopeFilter {
    /// `fsr`.
    Fsr,
    /// `nis`.
    Nis,
    /// `linear`.
    Linear,
    /// `nearest`.
    Nearest,
    /// `pixel`.
    Pixel,
}

impl GamescopeFilter {
    /// Every filter, in Classic's select order (after "None").
    pub const ALL: [Self; 5] = [
        Self::Fsr,
        Self::Nis,
        Self::Linear,
        Self::Nearest,
        Self::Pixel,
    ];

    /// The TOML value.
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Fsr => "fsr",
            Self::Nis => "nis",
            Self::Linear => "linear",
            Self::Nearest => "nearest",
            Self::Pixel => "pixel",
        }
    }

    /// The select label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Fsr => "FSR",
            Self::Nis => "NIS",
            Self::Linear => "Linear",
            Self::Nearest => "Nearest",
            Self::Pixel => "Pixel",
        }
    }
}

/// Which resolution a preset select and its two fields edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResolutionTarget {
    /// What the game renders at (`internal_width` × `internal_height`).
    Internal,
    /// The display output (`output_width` × `output_height`).
    Output,
}

impl ResolutionTarget {
    /// Both, in Classic's order.
    pub const ALL: [Self; 2] = [Self::Internal, Self::Output];

    /// The field label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Internal => "Internal Resolution",
            Self::Output => "Output Resolution",
        }
    }

    /// The line under the label.
    #[must_use]
    pub fn help(self) -> &'static str {
        match self {
            Self::Internal => "Game renders at",
            Self::Output => "Display output",
        }
    }

    /// A stable id for focus ids and selectors.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::Output => "output",
        }
    }

    /// The width field.
    #[must_use]
    pub fn width(self) -> GamescopeNumber {
        match self {
            Self::Internal => GamescopeNumber::InternalWidth,
            Self::Output => GamescopeNumber::OutputWidth,
        }
    }

    /// The height field.
    #[must_use]
    pub fn height(self) -> GamescopeNumber {
        match self {
            Self::Internal => GamescopeNumber::InternalHeight,
            Self::Output => GamescopeNumber::OutputHeight,
        }
    }
}

/// A resolution preset (Classic `RESOLUTION_PRESETS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolutionPreset {
    /// The select value (`"1920x1080"`).
    pub value: &'static str,
    /// The select label.
    pub label: &'static str,
    /// Its width.
    pub width: u32,
    /// Its height.
    pub height: u32,
}

const fn preset(
    value: &'static str,
    label: &'static str,
    width: u32,
    height: u32,
) -> ResolutionPreset {
    ResolutionPreset {
        value,
        label,
        width,
        height,
    }
}

/// Every resolution preset, in Classic's select order (after "Custom").
pub const RESOLUTION_PRESETS: [ResolutionPreset; 8] = [
    preset("800x400", "800 x 400", 800, 400),
    preset("1280x720", "1280 x 720 (720p)", 1280, 720),
    preset("1920x1080", "1920 x 1080 (1080p)", 1920, 1080),
    preset("1920x1200", "1920 x 1200 (WUXGA)", 1920, 1200),
    preset("2560x1440", "2560 x 1440 (1440p)", 2560, 1440),
    preset("2560x1600", "2560 x 1600 (WQXGA)", 2560, 1600),
    preset("3440x1440", "3440 x 1440 (UW 1440p)", 3440, 1440),
    preset("3840x2160", "3840 x 2160 (4K)", 3840, 2160),
];

/// The preset with select value `value`; `""` ("Custom") and an unknown
/// value are none.
#[must_use]
pub fn resolution_preset(value: &str) -> Option<&'static ResolutionPreset> {
    RESOLUTION_PRESETS
        .iter()
        .find(|preset| preset.value == value)
}

/// The preset showing exactly `width` × `height`; none unless both are set
/// (`matchResolutionPreset`).
#[must_use]
pub fn match_resolution_preset(
    width: Option<u32>,
    height: Option<u32>,
) -> Option<&'static ResolutionPreset> {
    let (width, height) = (width?, height?);
    RESOLUTION_PRESETS
        .iter()
        .find(|preset| preset.width == width && preset.height == height)
}

/// One of the panel's check boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamescopeFlag {
    /// `fullscreen` (`-f`); clears `borderless`.
    Fullscreen,
    /// `borderless` (`-b`); clears `fullscreen`.
    Borderless,
    /// `grab_cursor`.
    GrabCursor,
    /// `force_grab_cursor`.
    ForceGrabCursor,
    /// `hdr_enabled`.
    Hdr,
    /// `allow_nested`.
    AllowNested,
}

impl GamescopeFlag {
    /// The Display Flags section's boxes, in Classic's order.
    pub const DISPLAY: [Self; 4] = [
        Self::Fullscreen,
        Self::Borderless,
        Self::GrabCursor,
        Self::ForceGrabCursor,
    ];

    /// The check box label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Fullscreen => "Fullscreen",
            Self::Borderless => "Borderless",
            Self::GrabCursor => "Grab cursor",
            Self::ForceGrabCursor => "Force grab cursor",
            Self::Hdr => "Enable HDR",
            Self::AllowNested => "Allow nested sessions",
        }
    }

    /// The CLI flag shown after the label, where Classic shows one.
    #[must_use]
    pub fn hint(self) -> Option<&'static str> {
        match self {
            Self::Fullscreen => Some("-f"),
            Self::Borderless => Some("-b"),
            Self::GrabCursor | Self::ForceGrabCursor | Self::Hdr | Self::AllowNested => None,
        }
    }

    /// A stable id for focus ids and selectors (the TOML key).
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Fullscreen => "fullscreen",
            Self::Borderless => "borderless",
            Self::GrabCursor => "grab_cursor",
            Self::ForceGrabCursor => "force_grab_cursor",
            Self::Hdr => "hdr_enabled",
            Self::AllowNested => "allow_nested",
        }
    }
}

/// One of the panel's number fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamescopeNumber {
    /// `internal_width`.
    InternalWidth,
    /// `internal_height`.
    InternalHeight,
    /// `output_width`.
    OutputWidth,
    /// `output_height`.
    OutputHeight,
    /// `frame_rate_limit`.
    FrameRateLimit,
    /// `fsr_sharpness` (0-20).
    FsrSharpness,
}

impl GamescopeNumber {
    /// Every number field.
    pub const ALL: [Self; 6] = [
        Self::InternalWidth,
        Self::InternalHeight,
        Self::OutputWidth,
        Self::OutputHeight,
        Self::FrameRateLimit,
        Self::FsrSharpness,
    ];

    /// A stable id for focus ids and selectors (the TOML key).
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::InternalWidth => "internal_width",
            Self::InternalHeight => "internal_height",
            Self::OutputWidth => "output_width",
            Self::OutputHeight => "output_height",
            Self::FrameRateLimit => "frame_rate_limit",
            Self::FsrSharpness => "fsr_sharpness",
        }
    }

    /// The accessible name (Classic labels only the last two; the
    /// resolution fields sit under their resolution's label).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::InternalWidth => "Internal Resolution width",
            Self::InternalHeight => "Internal Resolution height",
            Self::OutputWidth => "Output Resolution width",
            Self::OutputHeight => "Output Resolution height",
            Self::FrameRateLimit => "Frame Rate Limit",
            Self::FsrSharpness => "FSR Sharpness",
        }
    }

    /// The placeholder.
    #[must_use]
    pub fn placeholder(self) -> &'static str {
        match self {
            Self::InternalWidth | Self::InternalHeight | Self::OutputWidth | Self::OutputHeight => {
                "auto"
            }
            Self::FrameRateLimit => "unlimited",
            Self::FsrSharpness => "0-20",
        }
    }

    /// The value `text` stands for: empty (or blank) is none, ASCII digits in
    /// the field's range (1 or more; 0 to 20 for the sharpness) a value.
    /// Anything else is refused and nothing is saved; Classic's
    /// `parseOptionalInt` would save the leading digits or nothing.
    ///
    /// # Errors
    /// [`WHOLE_NUMBER_INVALID`] or [`SHARPNESS_INVALID`].
    pub fn parse(self, text: &str) -> Result<Option<u32>, &'static str> {
        let (min, max, error) = match self {
            Self::FsrSharpness => (0, SHARPNESS_MAX, SHARPNESS_INVALID),
            _ => (1, u32::MAX, WHOLE_NUMBER_INVALID),
        };
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        if !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(error);
        }
        match text.parse::<u32>() {
            Ok(value) if (min..=max).contains(&value) => Ok(Some(value)),
            _ => Err(error),
        }
    }
}

/// One of the panel's text fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamescopeText {
    /// A number field.
    Number(GamescopeNumber),
    /// "Extra arguments".
    ExtraArgs,
}

impl GamescopeText {
    /// A stable id for focus ids and selectors.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Number(field) => field.id(),
            Self::ExtraArgs => "extra_args",
        }
    }
}

/// The extra arguments `text` stands for: split on single spaces, empty
/// pieces dropped (Classic's `raw.split(' ').filter(a => a.length > 0)`).
#[must_use]
pub fn parse_extra_args(text: &str) -> Vec<String> {
    text.split(' ')
        .filter(|arg| !arg.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The extra arguments field's text (Classic's `extra_args.join(' ')`).
#[must_use]
pub fn extra_args_text(args: &[String]) -> String {
    args.join(" ")
}

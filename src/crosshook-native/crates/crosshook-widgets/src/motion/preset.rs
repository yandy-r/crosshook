//! [`MotionPreset`]: the nine named animations.

use std::time::Duration;

use gpui::{ease_in_out, ease_out_quint, linear, pulsating_between, Animation};

use crate::theme::{DurationToken, Theme};

/// What a preset changes. Every preset animates opacity, position or rotation only, never layout,
/// colour, blur or shadow, so a frame is a cheap compositor update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotionKind {
    /// A looping opacity pulse between `low` and `high` (`high` at the ends of a cycle, `low`
    /// midway).
    Pulse { low: f32, high: f32 },
    /// One full clockwise turn per cycle, looping (an SVG icon; see [`super::spin_svg`]).
    Spin,
    /// A one-shot enter: opacity 0 → 1 while moving `rise` logical pixels into place. Positive
    /// starts below and rises (a toast); negative starts above and drops (a dropdown).
    Enter { rise: f32 },
}

/// A named animation. Use it through [`super::animate`]
/// (or [`super::spin_svg`] for [`MotionPreset::OfflineSpin`]), which draws the static final state
/// whenever motion is not allowed.
///
/// | Preset | Keyframes name | Duration |
/// | --- | --- | --- |
/// | `LaunchPulse` | `crosshook-pulse` | 2 s |
/// | `LaunchPulseWaiting` | `crosshook-pulse-waiting` | 2 s |
/// | `LaunchOptimizationsPulse` | `crosshook-launch-optimizations-pulse` | 1.6 s |
/// | `HostToolPulse` | `crosshook-host-tool-dashboard-pulse` | 1.4 s |
/// | `SkeletonPulse` | `crosshook-skeleton-pulse` | 1.5 s |
/// | `SkeletonShimmer` | `crosshook-skeleton-shimmer` | `SkeletonDuration` token |
/// | `OfflineSpin` | `crosshook-offline-spin` | 0.9 s, linear |
/// | `SelectIn` | `crosshook-select-in` | 120 ms |
/// | `ToastSlideIn` | `crosshook-toast-slide-in` | 200 ms |
///
/// Durations without a token are literals; the skeleton shimmer reads the `SkeletonDuration`
/// token, so it follows the theme. The select-in does not scale (gpui divs cannot), and the
/// rise plus fade read the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MotionPreset {
    /// The active launch-pipeline node.
    LaunchPulse,
    /// A launch-pipeline node waiting on the user.
    LaunchPulseWaiting,
    /// The launch-optimizations autosave chip while saving.
    LaunchOptimizationsPulse,
    /// The host-tool dashboard's loading tiles.
    HostToolPulse,
    /// The health dashboard's skeleton cards.
    SkeletonPulse,
    /// The shared `crosshook-skeleton` placeholder ([`crate::skeleton::Skeleton`]).
    SkeletonShimmer,
    /// The offline badge's spinner.
    OfflineSpin,
    /// A select's dropdown opening.
    SelectIn,
    /// A toast entering.
    ToastSlideIn,
}

impl MotionPreset {
    /// Every preset, in the table's order.
    pub const ALL: [MotionPreset; 9] = [
        MotionPreset::LaunchPulse,
        MotionPreset::LaunchPulseWaiting,
        MotionPreset::LaunchOptimizationsPulse,
        MotionPreset::HostToolPulse,
        MotionPreset::SkeletonPulse,
        MotionPreset::SkeletonShimmer,
        MotionPreset::OfflineSpin,
        MotionPreset::SelectIn,
        MotionPreset::ToastSlideIn,
    ];

    /// The preset's CSS `@keyframes` name, kept for reference.
    pub const fn classic_keyframes(self) -> &'static str {
        match self {
            MotionPreset::LaunchPulse => "crosshook-pulse",
            MotionPreset::LaunchPulseWaiting => "crosshook-pulse-waiting",
            MotionPreset::LaunchOptimizationsPulse => "crosshook-launch-optimizations-pulse",
            MotionPreset::HostToolPulse => "crosshook-host-tool-dashboard-pulse",
            MotionPreset::SkeletonPulse => "crosshook-skeleton-pulse",
            MotionPreset::SkeletonShimmer => "crosshook-skeleton-shimmer",
            MotionPreset::OfflineSpin => "crosshook-offline-spin",
            MotionPreset::SelectIn => "crosshook-select-in",
            MotionPreset::ToastSlideIn => "crosshook-toast-slide-in",
        }
    }

    /// What the preset animates, with its keyframe values.
    pub const fn kind(self) -> MotionKind {
        match self {
            MotionPreset::LaunchPulse => MotionKind::Pulse {
                low: 0.45,
                high: 1.0,
            },
            MotionPreset::LaunchPulseWaiting => MotionKind::Pulse {
                low: 0.55,
                high: 1.0,
            },
            MotionPreset::LaunchOptimizationsPulse => MotionKind::Pulse {
                low: 0.72,
                high: 1.0,
            },
            MotionPreset::HostToolPulse => MotionKind::Pulse {
                low: 0.45,
                high: 0.85,
            },
            MotionPreset::SkeletonPulse => MotionKind::Pulse {
                low: 0.5,
                high: 1.0,
            },
            MotionPreset::SkeletonShimmer => MotionKind::Pulse {
                low: 0.5,
                high: 0.9,
            },
            MotionPreset::OfflineSpin => MotionKind::Spin,
            MotionPreset::SelectIn => MotionKind::Enter { rise: -4.0 },
            MotionPreset::ToastSlideIn => MotionKind::Enter { rise: 12.0 },
        }
    }

    /// Whether the preset loops while it is drawn. Looping presets request a frame every frame
    /// they are on screen; one-shot presets stop requesting frames when they finish.
    pub const fn repeats(self) -> bool {
        !matches!(self.kind(), MotionKind::Enter { .. })
    }

    /// One cycle of the preset under `theme`.
    pub fn duration(self, theme: &Theme) -> Duration {
        let ms = match self {
            MotionPreset::LaunchPulse | MotionPreset::LaunchPulseWaiting => 2000,
            MotionPreset::LaunchOptimizationsPulse => 1600,
            MotionPreset::HostToolPulse => 1400,
            MotionPreset::SkeletonPulse => 1500,
            MotionPreset::SkeletonShimmer => {
                return theme.duration(DurationToken::SkeletonDuration)
            }
            MotionPreset::OfflineSpin => 900,
            MotionPreset::SelectIn => 120,
            MotionPreset::ToastSlideIn => 200,
        };
        Duration::from_millis(ms)
    }

    /// The gpui animation for this preset, ignoring the motion preference. Callers normally use
    /// [`super::preset_animation`], which returns `None` when motion is not allowed.
    pub(super) fn build(self, theme: &Theme) -> Animation {
        let animation = Animation::new(self.duration(theme));
        match self.kind() {
            MotionKind::Pulse { low, high } => animation
                .repeat()
                // `pulsating_between` starts at the midpoint rather than at a cycle's start
                // (`high` for the launch pulses, `low` for the skeletons). Both read the same
                // once looping, so the shared easing is kept.
                .with_easing(pulsating_between(low, high)),
            MotionKind::Spin => animation.repeat().with_easing(linear),
            MotionKind::Enter { .. } => animation.with_easing(ease_out_quint()),
        }
    }
}

/// A common transition duration from the theme tokens. Under the theme's reduced motion both
/// are zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Transition {
    /// `--crosshook-transition-fast` (140 ms): hovers, presses, small state changes.
    Fast,
    /// `--crosshook-transition-standard` (220 ms): panels, drawers, larger moves.
    Standard,
}

impl Transition {
    /// The token this transition reads.
    pub const fn token(self) -> DurationToken {
        match self {
            Transition::Fast => DurationToken::TransitionFast,
            Transition::Standard => DurationToken::TransitionStandard,
        }
    }

    /// The transition's duration under `theme`.
    pub fn duration(self, theme: &Theme) -> Duration {
        theme.duration(self.token())
    }

    /// The gpui animation for this transition (eased in and out), ignoring the preference.
    pub(super) fn build(self, theme: &Theme) -> Animation {
        Animation::new(self.duration(theme)).with_easing(ease_in_out)
    }
}

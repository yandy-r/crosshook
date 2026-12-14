// The native UI's design tokens, maintained by hand. This file is their source of truth: edit
// the values here (see `docs/internal-docs/design-tokens.md` § Native theme tokens). The
// table started as a copy of Classic's `variables.css`; Classic tokens with no native token:
//   --crosshook-color-accent-rgb: channel triplet for CSS rgba(); native code uses ColorToken::Accent
//   --crosshook-community-toolbar-columns: CSS grid template; the native Community layout (M4-01) owns it
//   --crosshook-custom-env-fields-columns: CSS grid template; the native environment editor (M3-01) owns it
//   --crosshook-font-body: embedded Inter replaces the CSS font stack (theme/fonts.rs)
//   --crosshook-font-mono: embedded JetBrains Mono replaces the CSS font stack (theme/fonts.rs)
//   --crosshook-library-card-aspect: CSS aspect-ratio; the native Library grid (M2-01) owns it
//   --crosshook-settings-grid-columns: CSS grid template; the native Settings layout (M3-06) owns it
//   @media (forced-colors: active): CSS system colours; OS high-contrast detection is M1-46

use super::value::{
    rgba8, Block, ColorExpr, Condition, DurationExpr, LengthExpr, ShadowExpr, ShadowLit,
};

/// Colour tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ColorToken {
    /// `--crosshook-color-bg`
    Bg,
    /// `--crosshook-color-bg-elevated`
    BgElevated,
    /// `--crosshook-color-surface`
    Surface,
    /// `--crosshook-color-surface-strong`
    SurfaceStrong,
    /// `--crosshook-color-surface-1`
    Surface1,
    /// `--crosshook-color-border`
    Border,
    /// `--crosshook-color-border-strong`
    BorderStrong,
    /// `--crosshook-library-card-control-border`
    LibraryCardControlBorder,
    /// `--crosshook-library-card-control-surface`
    LibraryCardControlSurface,
    /// `--crosshook-library-card-control-surface-hover`
    LibraryCardControlSurfaceHover,
    /// `--crosshook-library-card-btn-border`
    LibraryCardBtnBorder,
    /// `--crosshook-library-card-btn-bg`
    LibraryCardBtnBg,
    /// `--crosshook-library-card-btn-bg-hover`
    LibraryCardBtnBgHover,
    /// `--crosshook-color-border-muted`
    BorderMuted,
    /// `--crosshook-color-text`
    Text,
    /// `--crosshook-color-text-muted`
    TextMuted,
    /// `--crosshook-color-text-subtle`
    TextSubtle,
    /// `--crosshook-color-accent`
    Accent,
    /// `--crosshook-color-accent-strong`
    AccentStrong,
    /// `--crosshook-color-accent-soft`
    AccentSoft,
    /// `--crosshook-color-accent-glow`
    AccentGlow,
    /// `--crosshook-color-accent-fill`
    AccentFill,
    /// `--crosshook-color-accent-fill-deep`
    AccentFillDeep,
    /// `--crosshook-color-on-accent-fill`
    OnAccentFill,
    /// `--crosshook-focus-ring-inner`
    FocusRingInner,
    /// `--crosshook-color-success`
    Success,
    /// `--crosshook-color-warning`
    Warning,
    /// `--crosshook-color-danger`
    Danger,
    /// `--crosshook-color-capability-available`
    CapabilityAvailable,
    /// `--crosshook-color-capability-available-bg`
    CapabilityAvailableBg,
    /// `--crosshook-color-capability-available-border`
    CapabilityAvailableBorder,
    /// `--crosshook-color-capability-degraded`
    CapabilityDegraded,
    /// `--crosshook-color-capability-degraded-bg`
    CapabilityDegradedBg,
    /// `--crosshook-color-capability-degraded-border`
    CapabilityDegradedBorder,
    /// `--crosshook-color-capability-unavailable`
    CapabilityUnavailable,
    /// `--crosshook-color-capability-unavailable-bg`
    CapabilityUnavailableBg,
    /// `--crosshook-color-capability-unavailable-border`
    CapabilityUnavailableBorder,
    /// `--crosshook-color-on-success`
    OnSuccess,
    /// `--crosshook-color-on-error`
    OnError,
    /// `--crosshook-color-on-accent-strong`
    OnAccentStrong,
    /// `--crosshook-color-not-configured-bg`
    NotConfiguredBg,
    /// `--crosshook-color-not-configured-text`
    NotConfiguredText,
    /// `--crosshook-color-not-configured-label`
    NotConfiguredLabel,
    /// `--crosshook-color-pipeline-connector-success`
    PipelineConnectorSuccess,
    /// `--crosshook-color-pipeline-connector-active`
    PipelineConnectorActive,
    /// `--crosshook-color-pipeline-connector-error`
    PipelineConnectorError,
    /// `--crosshook-color-pipeline-connector-waiting`
    PipelineConnectorWaiting,
    /// `--crosshook-color-danger-bg`
    DangerBg,
    /// `--crosshook-divider-color`
    DividerColor,
    /// `--crosshook-dashboard-pill-bg`
    DashboardPillBg,
    /// `--crosshook-dashboard-pill-border`
    DashboardPillBorder,
    /// `--crosshook-dashboard-kv-row-border`
    DashboardKvRowBorder,
    /// `--crosshook-gradient-proton-panel-top-08`
    GradientProtonPanelTop08,
    /// `--crosshook-gradient-proton-panel-top-06`
    GradientProtonPanelTop06,
    /// `--crosshook-gradient-proton-panel-bottom-014`
    GradientProtonPanelBottom014,
    /// `--crosshook-gradient-proton-panel-bottom-012`
    GradientProtonPanelBottom012,
    /// `--crosshook-gradient-proton-panel-bottom-010`
    GradientProtonPanelBottom010,
    /// `--crosshook-proton-manager-panel-border`
    ProtonManagerPanelBorder,
    /// `--crosshook-offline-ready`
    OfflineReady,
    /// `--crosshook-offline-partial`
    OfflinePartial,
    /// `--crosshook-offline-not-ready`
    OfflineNotReady,
    /// `--crosshook-offline-unknown`
    OfflineUnknown,
    /// `--crosshook-community-cache-border`
    CommunityCacheBorder,
    /// `--crosshook-community-cache-bg`
    CommunityCacheBg,
    /// `--crosshook-color-diff-add`
    DiffAdd,
    /// `--crosshook-color-diff-add-bg`
    DiffAddBg,
    /// `--crosshook-color-diff-remove`
    DiffRemove,
    /// `--crosshook-color-diff-remove-bg`
    DiffRemoveBg,
    /// `--crosshook-color-diff-meta`
    DiffMeta,
    /// `--crosshook-color-info`
    Info,
    /// `--crosshook-protondb-accent-border`
    ProtondbAccentBorder,
    /// `--crosshook-protondb-accent-bg-08`
    ProtondbAccentBg08,
    /// `--crosshook-protondb-accent-bg-14`
    ProtondbAccentBg14,
    /// `--crosshook-autosave-saving-bg`
    AutosaveSavingBg,
    /// `--crosshook-autosave-saving-border`
    AutosaveSavingBorder,
    /// `--crosshook-autosave-success-bg`
    AutosaveSuccessBg,
    /// `--crosshook-autosave-success-border`
    AutosaveSuccessBorder,
    /// `--crosshook-autosave-warning-bg`
    AutosaveWarningBg,
    /// `--crosshook-autosave-warning-border`
    AutosaveWarningBorder,
    /// `--crosshook-autosave-error-bg`
    AutosaveErrorBg,
    /// `--crosshook-autosave-error-border`
    AutosaveErrorBorder,
    /// `--crosshook-skeleton-color-to`
    SkeletonColorTo,
    /// `--crosshook-palette-border-on-dark`
    PaletteBorderOnDark,
    /// `--crosshook-palette-bg-dark-98`
    PaletteBgDark98,
    /// `--crosshook-palette-bg-dark-90`
    PaletteBgDark90,
}

impl ColorToken {
    /// Every ColorToken, in declaration order.
    pub const ALL: [ColorToken; 85] = [
        ColorToken::Bg,
        ColorToken::BgElevated,
        ColorToken::Surface,
        ColorToken::SurfaceStrong,
        ColorToken::Surface1,
        ColorToken::Border,
        ColorToken::BorderStrong,
        ColorToken::LibraryCardControlBorder,
        ColorToken::LibraryCardControlSurface,
        ColorToken::LibraryCardControlSurfaceHover,
        ColorToken::LibraryCardBtnBorder,
        ColorToken::LibraryCardBtnBg,
        ColorToken::LibraryCardBtnBgHover,
        ColorToken::BorderMuted,
        ColorToken::Text,
        ColorToken::TextMuted,
        ColorToken::TextSubtle,
        ColorToken::Accent,
        ColorToken::AccentStrong,
        ColorToken::AccentSoft,
        ColorToken::AccentGlow,
        ColorToken::AccentFill,
        ColorToken::AccentFillDeep,
        ColorToken::OnAccentFill,
        ColorToken::FocusRingInner,
        ColorToken::Success,
        ColorToken::Warning,
        ColorToken::Danger,
        ColorToken::CapabilityAvailable,
        ColorToken::CapabilityAvailableBg,
        ColorToken::CapabilityAvailableBorder,
        ColorToken::CapabilityDegraded,
        ColorToken::CapabilityDegradedBg,
        ColorToken::CapabilityDegradedBorder,
        ColorToken::CapabilityUnavailable,
        ColorToken::CapabilityUnavailableBg,
        ColorToken::CapabilityUnavailableBorder,
        ColorToken::OnSuccess,
        ColorToken::OnError,
        ColorToken::OnAccentStrong,
        ColorToken::NotConfiguredBg,
        ColorToken::NotConfiguredText,
        ColorToken::NotConfiguredLabel,
        ColorToken::PipelineConnectorSuccess,
        ColorToken::PipelineConnectorActive,
        ColorToken::PipelineConnectorError,
        ColorToken::PipelineConnectorWaiting,
        ColorToken::DangerBg,
        ColorToken::DividerColor,
        ColorToken::DashboardPillBg,
        ColorToken::DashboardPillBorder,
        ColorToken::DashboardKvRowBorder,
        ColorToken::GradientProtonPanelTop08,
        ColorToken::GradientProtonPanelTop06,
        ColorToken::GradientProtonPanelBottom014,
        ColorToken::GradientProtonPanelBottom012,
        ColorToken::GradientProtonPanelBottom010,
        ColorToken::ProtonManagerPanelBorder,
        ColorToken::OfflineReady,
        ColorToken::OfflinePartial,
        ColorToken::OfflineNotReady,
        ColorToken::OfflineUnknown,
        ColorToken::CommunityCacheBorder,
        ColorToken::CommunityCacheBg,
        ColorToken::DiffAdd,
        ColorToken::DiffAddBg,
        ColorToken::DiffRemove,
        ColorToken::DiffRemoveBg,
        ColorToken::DiffMeta,
        ColorToken::Info,
        ColorToken::ProtondbAccentBorder,
        ColorToken::ProtondbAccentBg08,
        ColorToken::ProtondbAccentBg14,
        ColorToken::AutosaveSavingBg,
        ColorToken::AutosaveSavingBorder,
        ColorToken::AutosaveSuccessBg,
        ColorToken::AutosaveSuccessBorder,
        ColorToken::AutosaveWarningBg,
        ColorToken::AutosaveWarningBorder,
        ColorToken::AutosaveErrorBg,
        ColorToken::AutosaveErrorBorder,
        ColorToken::SkeletonColorTo,
        ColorToken::PaletteBorderOnDark,
        ColorToken::PaletteBgDark98,
        ColorToken::PaletteBgDark90,
    ];

    /// The Classic CSS custom property this token mirrors.
    pub const fn css_name(self) -> &'static str {
        match self {
            ColorToken::Bg => "--crosshook-color-bg",
            ColorToken::BgElevated => "--crosshook-color-bg-elevated",
            ColorToken::Surface => "--crosshook-color-surface",
            ColorToken::SurfaceStrong => "--crosshook-color-surface-strong",
            ColorToken::Surface1 => "--crosshook-color-surface-1",
            ColorToken::Border => "--crosshook-color-border",
            ColorToken::BorderStrong => "--crosshook-color-border-strong",
            ColorToken::LibraryCardControlBorder => "--crosshook-library-card-control-border",
            ColorToken::LibraryCardControlSurface => "--crosshook-library-card-control-surface",
            ColorToken::LibraryCardControlSurfaceHover => {
                "--crosshook-library-card-control-surface-hover"
            }
            ColorToken::LibraryCardBtnBorder => "--crosshook-library-card-btn-border",
            ColorToken::LibraryCardBtnBg => "--crosshook-library-card-btn-bg",
            ColorToken::LibraryCardBtnBgHover => "--crosshook-library-card-btn-bg-hover",
            ColorToken::BorderMuted => "--crosshook-color-border-muted",
            ColorToken::Text => "--crosshook-color-text",
            ColorToken::TextMuted => "--crosshook-color-text-muted",
            ColorToken::TextSubtle => "--crosshook-color-text-subtle",
            ColorToken::Accent => "--crosshook-color-accent",
            ColorToken::AccentStrong => "--crosshook-color-accent-strong",
            ColorToken::AccentSoft => "--crosshook-color-accent-soft",
            ColorToken::AccentGlow => "--crosshook-color-accent-glow",
            ColorToken::AccentFill => "--crosshook-color-accent-fill",
            ColorToken::AccentFillDeep => "--crosshook-color-accent-fill-deep",
            ColorToken::OnAccentFill => "--crosshook-color-on-accent-fill",
            ColorToken::FocusRingInner => "--crosshook-focus-ring-inner",
            ColorToken::Success => "--crosshook-color-success",
            ColorToken::Warning => "--crosshook-color-warning",
            ColorToken::Danger => "--crosshook-color-danger",
            ColorToken::CapabilityAvailable => "--crosshook-color-capability-available",
            ColorToken::CapabilityAvailableBg => "--crosshook-color-capability-available-bg",
            ColorToken::CapabilityAvailableBorder => {
                "--crosshook-color-capability-available-border"
            }
            ColorToken::CapabilityDegraded => "--crosshook-color-capability-degraded",
            ColorToken::CapabilityDegradedBg => "--crosshook-color-capability-degraded-bg",
            ColorToken::CapabilityDegradedBorder => "--crosshook-color-capability-degraded-border",
            ColorToken::CapabilityUnavailable => "--crosshook-color-capability-unavailable",
            ColorToken::CapabilityUnavailableBg => "--crosshook-color-capability-unavailable-bg",
            ColorToken::CapabilityUnavailableBorder => {
                "--crosshook-color-capability-unavailable-border"
            }
            ColorToken::OnSuccess => "--crosshook-color-on-success",
            ColorToken::OnError => "--crosshook-color-on-error",
            ColorToken::OnAccentStrong => "--crosshook-color-on-accent-strong",
            ColorToken::NotConfiguredBg => "--crosshook-color-not-configured-bg",
            ColorToken::NotConfiguredText => "--crosshook-color-not-configured-text",
            ColorToken::NotConfiguredLabel => "--crosshook-color-not-configured-label",
            ColorToken::PipelineConnectorSuccess => "--crosshook-color-pipeline-connector-success",
            ColorToken::PipelineConnectorActive => "--crosshook-color-pipeline-connector-active",
            ColorToken::PipelineConnectorError => "--crosshook-color-pipeline-connector-error",
            ColorToken::PipelineConnectorWaiting => "--crosshook-color-pipeline-connector-waiting",
            ColorToken::DangerBg => "--crosshook-color-danger-bg",
            ColorToken::DividerColor => "--crosshook-divider-color",
            ColorToken::DashboardPillBg => "--crosshook-dashboard-pill-bg",
            ColorToken::DashboardPillBorder => "--crosshook-dashboard-pill-border",
            ColorToken::DashboardKvRowBorder => "--crosshook-dashboard-kv-row-border",
            ColorToken::GradientProtonPanelTop08 => "--crosshook-gradient-proton-panel-top-08",
            ColorToken::GradientProtonPanelTop06 => "--crosshook-gradient-proton-panel-top-06",
            ColorToken::GradientProtonPanelBottom014 => {
                "--crosshook-gradient-proton-panel-bottom-014"
            }
            ColorToken::GradientProtonPanelBottom012 => {
                "--crosshook-gradient-proton-panel-bottom-012"
            }
            ColorToken::GradientProtonPanelBottom010 => {
                "--crosshook-gradient-proton-panel-bottom-010"
            }
            ColorToken::ProtonManagerPanelBorder => "--crosshook-proton-manager-panel-border",
            ColorToken::OfflineReady => "--crosshook-offline-ready",
            ColorToken::OfflinePartial => "--crosshook-offline-partial",
            ColorToken::OfflineNotReady => "--crosshook-offline-not-ready",
            ColorToken::OfflineUnknown => "--crosshook-offline-unknown",
            ColorToken::CommunityCacheBorder => "--crosshook-community-cache-border",
            ColorToken::CommunityCacheBg => "--crosshook-community-cache-bg",
            ColorToken::DiffAdd => "--crosshook-color-diff-add",
            ColorToken::DiffAddBg => "--crosshook-color-diff-add-bg",
            ColorToken::DiffRemove => "--crosshook-color-diff-remove",
            ColorToken::DiffRemoveBg => "--crosshook-color-diff-remove-bg",
            ColorToken::DiffMeta => "--crosshook-color-diff-meta",
            ColorToken::Info => "--crosshook-color-info",
            ColorToken::ProtondbAccentBorder => "--crosshook-protondb-accent-border",
            ColorToken::ProtondbAccentBg08 => "--crosshook-protondb-accent-bg-08",
            ColorToken::ProtondbAccentBg14 => "--crosshook-protondb-accent-bg-14",
            ColorToken::AutosaveSavingBg => "--crosshook-autosave-saving-bg",
            ColorToken::AutosaveSavingBorder => "--crosshook-autosave-saving-border",
            ColorToken::AutosaveSuccessBg => "--crosshook-autosave-success-bg",
            ColorToken::AutosaveSuccessBorder => "--crosshook-autosave-success-border",
            ColorToken::AutosaveWarningBg => "--crosshook-autosave-warning-bg",
            ColorToken::AutosaveWarningBorder => "--crosshook-autosave-warning-border",
            ColorToken::AutosaveErrorBg => "--crosshook-autosave-error-bg",
            ColorToken::AutosaveErrorBorder => "--crosshook-autosave-error-border",
            ColorToken::SkeletonColorTo => "--crosshook-skeleton-color-to",
            ColorToken::PaletteBorderOnDark => "--crosshook-palette-border-on-dark",
            ColorToken::PaletteBgDark98 => "--crosshook-palette-bg-dark-98",
            ColorToken::PaletteBgDark90 => "--crosshook-palette-bg-dark-90",
        }
    }
}

/// Length tokens, in logical pixels before UI scale and density.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LengthToken {
    /// `--crosshook-protonup-catalog-provider-toggle-gap`
    ProtonupCatalogProviderToggleGap,
    /// `--crosshook-protonup-catalog-provider-toggle-margin-top`
    ProtonupCatalogProviderToggleMarginTop,
    /// `--crosshook-radius-lg`
    RadiusLg,
    /// `--crosshook-radius-md`
    RadiusMd,
    /// `--crosshook-radius-sm`
    RadiusSm,
    /// `--crosshook-touch-target-min`
    TouchTargetMin,
    /// `--crosshook-touch-target-compact`
    TouchTargetCompact,
    /// `--crosshook-button-height-compact`
    ButtonHeightCompact,
    /// `--crosshook-subtab-min-height`
    SubtabMinHeight,
    /// `--crosshook-subtab-padding-inline`
    SubtabPaddingInline,
    /// `--crosshook-panel-padding`
    PanelPadding,
    /// `--crosshook-card-padding`
    CardPadding,
    /// `--crosshook-settings-grid-gap`
    SettingsGridGap,
    /// `--crosshook-community-profile-grid-min`
    CommunityProfileGridMin,
    /// `--crosshook-console-drawer-handle-height`
    ConsoleDrawerHandleHeight,
    /// `--crosshook-content-console-gap`
    ContentConsoleGap,
    /// `--crosshook-grid-gap`
    GridGap,
    /// `--crosshook-library-card-width`
    LibraryCardWidth,
    /// `--crosshook-library-card-footer-height`
    LibraryCardFooterHeight,
    /// `--crosshook-library-grid-gap`
    LibraryGridGap,
    /// `--crosshook-custom-env-rows-gap`
    CustomEnvRowsGap,
    /// `--crosshook-custom-env-row-gap`
    CustomEnvRowGap,
    /// `--crosshook-custom-env-fields-gap`
    CustomEnvFieldsGap,
    /// `--crosshook-custom-env-add-margin-top`
    CustomEnvAddMarginTop,
    /// `--crosshook-page-padding`
    PagePadding,
    /// `--crosshook-modal-width`
    ModalWidth,
    /// `--crosshook-modal-max-height`
    ModalMaxHeight,
    /// `--crosshook-modal-offset`
    ModalOffset,
    /// `--crosshook-modal-body-gap`
    ModalBodyGap,
    /// `--crosshook-modal-body-padding-inline`
    ModalBodyPaddingInline,
    /// `--crosshook-protondb-panel-gap`
    ProtondbPanelGap,
    /// `--crosshook-protondb-panel-margin-top`
    ProtondbPanelMarginTop,
    /// `--crosshook-media-slot-preview-radius`
    MediaSlotPreviewRadius,
}

impl LengthToken {
    /// Every LengthToken, in declaration order.
    pub const ALL: [LengthToken; 33] = [
        LengthToken::ProtonupCatalogProviderToggleGap,
        LengthToken::ProtonupCatalogProviderToggleMarginTop,
        LengthToken::RadiusLg,
        LengthToken::RadiusMd,
        LengthToken::RadiusSm,
        LengthToken::TouchTargetMin,
        LengthToken::TouchTargetCompact,
        LengthToken::ButtonHeightCompact,
        LengthToken::SubtabMinHeight,
        LengthToken::SubtabPaddingInline,
        LengthToken::PanelPadding,
        LengthToken::CardPadding,
        LengthToken::SettingsGridGap,
        LengthToken::CommunityProfileGridMin,
        LengthToken::ConsoleDrawerHandleHeight,
        LengthToken::ContentConsoleGap,
        LengthToken::GridGap,
        LengthToken::LibraryCardWidth,
        LengthToken::LibraryCardFooterHeight,
        LengthToken::LibraryGridGap,
        LengthToken::CustomEnvRowsGap,
        LengthToken::CustomEnvRowGap,
        LengthToken::CustomEnvFieldsGap,
        LengthToken::CustomEnvAddMarginTop,
        LengthToken::PagePadding,
        LengthToken::ModalWidth,
        LengthToken::ModalMaxHeight,
        LengthToken::ModalOffset,
        LengthToken::ModalBodyGap,
        LengthToken::ModalBodyPaddingInline,
        LengthToken::ProtondbPanelGap,
        LengthToken::ProtondbPanelMarginTop,
        LengthToken::MediaSlotPreviewRadius,
    ];

    /// The Classic CSS custom property this token mirrors.
    pub const fn css_name(self) -> &'static str {
        match self {
            LengthToken::ProtonupCatalogProviderToggleGap => {
                "--crosshook-protonup-catalog-provider-toggle-gap"
            }
            LengthToken::ProtonupCatalogProviderToggleMarginTop => {
                "--crosshook-protonup-catalog-provider-toggle-margin-top"
            }
            LengthToken::RadiusLg => "--crosshook-radius-lg",
            LengthToken::RadiusMd => "--crosshook-radius-md",
            LengthToken::RadiusSm => "--crosshook-radius-sm",
            LengthToken::TouchTargetMin => "--crosshook-touch-target-min",
            LengthToken::TouchTargetCompact => "--crosshook-touch-target-compact",
            LengthToken::ButtonHeightCompact => "--crosshook-button-height-compact",
            LengthToken::SubtabMinHeight => "--crosshook-subtab-min-height",
            LengthToken::SubtabPaddingInline => "--crosshook-subtab-padding-inline",
            LengthToken::PanelPadding => "--crosshook-panel-padding",
            LengthToken::CardPadding => "--crosshook-card-padding",
            LengthToken::SettingsGridGap => "--crosshook-settings-grid-gap",
            LengthToken::CommunityProfileGridMin => "--crosshook-community-profile-grid-min",
            LengthToken::ConsoleDrawerHandleHeight => "--crosshook-console-drawer-handle-height",
            LengthToken::ContentConsoleGap => "--crosshook-content-console-gap",
            LengthToken::GridGap => "--crosshook-grid-gap",
            LengthToken::LibraryCardWidth => "--crosshook-library-card-width",
            LengthToken::LibraryCardFooterHeight => "--crosshook-library-card-footer-height",
            LengthToken::LibraryGridGap => "--crosshook-library-grid-gap",
            LengthToken::CustomEnvRowsGap => "--crosshook-custom-env-rows-gap",
            LengthToken::CustomEnvRowGap => "--crosshook-custom-env-row-gap",
            LengthToken::CustomEnvFieldsGap => "--crosshook-custom-env-fields-gap",
            LengthToken::CustomEnvAddMarginTop => "--crosshook-custom-env-add-margin-top",
            LengthToken::PagePadding => "--crosshook-page-padding",
            LengthToken::ModalWidth => "--crosshook-modal-width",
            LengthToken::ModalMaxHeight => "--crosshook-modal-max-height",
            LengthToken::ModalOffset => "--crosshook-modal-offset",
            LengthToken::ModalBodyGap => "--crosshook-modal-body-gap",
            LengthToken::ModalBodyPaddingInline => "--crosshook-modal-body-padding-inline",
            LengthToken::ProtondbPanelGap => "--crosshook-protondb-panel-gap",
            LengthToken::ProtondbPanelMarginTop => "--crosshook-protondb-panel-margin-top",
            LengthToken::MediaSlotPreviewRadius => "--crosshook-media-slot-preview-radius",
        }
    }

    /// Whether density scales this token (paddings, gaps, margins and offsets).
    pub const fn is_spacing(self) -> bool {
        matches!(
            self,
            LengthToken::ProtonupCatalogProviderToggleGap
                | LengthToken::ProtonupCatalogProviderToggleMarginTop
                | LengthToken::SubtabPaddingInline
                | LengthToken::PanelPadding
                | LengthToken::CardPadding
                | LengthToken::SettingsGridGap
                | LengthToken::ContentConsoleGap
                | LengthToken::GridGap
                | LengthToken::LibraryGridGap
                | LengthToken::CustomEnvRowsGap
                | LengthToken::CustomEnvRowGap
                | LengthToken::CustomEnvFieldsGap
                | LengthToken::CustomEnvAddMarginTop
                | LengthToken::PagePadding
                | LengthToken::ModalOffset
                | LengthToken::ModalBodyGap
                | LengthToken::ModalBodyPaddingInline
                | LengthToken::ProtondbPanelGap
                | LengthToken::ProtondbPanelMarginTop
        )
    }
}

/// Transition and animation durations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DurationToken {
    /// `--crosshook-transition-fast`
    TransitionFast,
    /// `--crosshook-transition-standard`
    TransitionStandard,
    /// `--crosshook-skeleton-duration`
    SkeletonDuration,
}

impl DurationToken {
    /// Every DurationToken, in declaration order.
    pub const ALL: [DurationToken; 3] = [
        DurationToken::TransitionFast,
        DurationToken::TransitionStandard,
        DurationToken::SkeletonDuration,
    ];

    /// The Classic CSS custom property this token mirrors.
    pub const fn css_name(self) -> &'static str {
        match self {
            DurationToken::TransitionFast => "--crosshook-transition-fast",
            DurationToken::TransitionStandard => "--crosshook-transition-standard",
            DurationToken::SkeletonDuration => "--crosshook-skeleton-duration",
        }
    }
}

/// Static container shadows (no blur filters).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ShadowToken {
    /// `--crosshook-proton-manager-header-shadow`
    ProtonManagerHeaderShadow,
    /// `--crosshook-shadow-soft`
    Soft,
    /// `--crosshook-shadow-strong`
    Strong,
}

impl ShadowToken {
    /// Every ShadowToken, in declaration order.
    pub const ALL: [ShadowToken; 3] = [
        ShadowToken::ProtonManagerHeaderShadow,
        ShadowToken::Soft,
        ShadowToken::Strong,
    ];

    /// The Classic CSS custom property this token mirrors.
    pub const fn css_name(self) -> &'static str {
        match self {
            ShadowToken::ProtonManagerHeaderShadow => "--crosshook-proton-manager-header-shadow",
            ShadowToken::Soft => "--crosshook-shadow-soft",
            ShadowToken::Strong => "--crosshook-shadow-strong",
        }
    }
}

/// The token blocks in cascade order (specificity, then source order). The first block is the
/// unconditional `:root` defaults and declares every token; later blocks only override them.
pub(super) const BLOCKS: &[Block] = &[
    // :root
    Block {
        when: Condition {
            high_contrast: false,
            controller_mode: false,
            max_width: None,
            max_height: None,
        },
        colors: &[
            (ColorToken::Bg, ColorExpr::Lit(rgba8(0x18, 0x1a, 0x24, 1.0))),
            (
                ColorToken::BgElevated,
                ColorExpr::Lit(rgba8(0x1f, 0x22, 0x33, 1.0)),
            ),
            (
                ColorToken::Surface,
                ColorExpr::Lit(rgba8(0x14, 0x16, 0x20, 1.0)),
            ),
            (
                ColorToken::SurfaceStrong,
                ColorExpr::Lit(rgba8(0x0c, 0x11, 0x20, 1.0)),
            ),
            (
                ColorToken::Surface1,
                ColorExpr::Lit(rgba8(0x1a, 0x1d, 0x28, 1.0)),
            ),
            (
                ColorToken::Border,
                ColorExpr::Lit(rgba8(0xe0, 0xe0, 0xe0, 0.12)),
            ),
            (
                ColorToken::BorderStrong,
                ColorExpr::Lit(rgba8(0xe0, 0xe0, 0xe0, 0.22)),
            ),
            (
                ColorToken::LibraryCardControlBorder,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 0.22)),
            ),
            (
                ColorToken::LibraryCardControlSurface,
                ColorExpr::Lit(rgba8(0x0a, 0x0e, 0x1c, 0.55)),
            ),
            (
                ColorToken::LibraryCardControlSurfaceHover,
                ColorExpr::Lit(rgba8(0x0a, 0x0e, 0x1c, 0.72)),
            ),
            (
                ColorToken::LibraryCardBtnBorder,
                ColorExpr::Lit(rgba8(0x6b, 0xa3, 0xd9, 0.55)),
            ),
            (
                ColorToken::LibraryCardBtnBg,
                ColorExpr::Lit(rgba8(0x6b, 0xa3, 0xd9, 0.2)),
            ),
            (
                ColorToken::LibraryCardBtnBgHover,
                ColorExpr::Lit(rgba8(0x6b, 0xa3, 0xd9, 0.32)),
            ),
            (
                ColorToken::BorderMuted,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 0.1)),
            ),
            (
                ColorToken::Text,
                ColorExpr::Lit(rgba8(0xe0, 0xe0, 0xe0, 1.0)),
            ),
            (
                ColorToken::TextMuted,
                ColorExpr::Lit(rgba8(0xe0, 0xe0, 0xe0, 0.76)),
            ),
            (
                ColorToken::TextSubtle,
                ColorExpr::Lit(rgba8(0xe0, 0xe0, 0xe0, 0.56)),
            ),
            (
                ColorToken::Accent,
                ColorExpr::Lit(rgba8(0x4a, 0x7d, 0xb5, 1.0)),
            ),
            (
                ColorToken::AccentStrong,
                ColorExpr::Lit(rgba8(0x6b, 0xa3, 0xd9, 1.0)),
            ),
            (
                ColorToken::AccentSoft,
                ColorExpr::Lit(rgba8(0x4a, 0x7d, 0xb5, 0.16)),
            ),
            (
                ColorToken::AccentGlow,
                ColorExpr::Lit(rgba8(0x6b, 0xa3, 0xd9, 0.22)),
            ),
            (
                ColorToken::AccentFill,
                ColorExpr::Lit(rgba8(0x43, 0x70, 0xa3, 1.0)),
            ),
            (
                ColorToken::AccentFillDeep,
                ColorExpr::Lit(rgba8(0x3a, 0x61, 0x8d, 1.0)),
            ),
            (
                ColorToken::OnAccentFill,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 1.0)),
            ),
            (
                ColorToken::FocusRingInner,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 0.06)),
            ),
            (
                ColorToken::Success,
                ColorExpr::Lit(rgba8(0x28, 0xc7, 0x6f, 1.0)),
            ),
            (
                ColorToken::Warning,
                ColorExpr::Lit(rgba8(0xf5, 0xc5, 0x42, 1.0)),
            ),
            (
                ColorToken::Danger,
                ColorExpr::Lit(rgba8(0xff, 0x75, 0x8f, 1.0)),
            ),
            (
                ColorToken::CapabilityAvailable,
                ColorExpr::Lit(rgba8(0x4a, 0xde, 0x80, 1.0)),
            ),
            (
                ColorToken::CapabilityAvailableBg,
                ColorExpr::Lit(rgba8(0x4a, 0xde, 0x80, 0.12)),
            ),
            (
                ColorToken::CapabilityAvailableBorder,
                ColorExpr::Lit(rgba8(0x4a, 0xde, 0x80, 0.28)),
            ),
            (
                ColorToken::CapabilityDegraded,
                ColorExpr::Lit(rgba8(0xfb, 0xbf, 0x24, 1.0)),
            ),
            (
                ColorToken::CapabilityDegradedBg,
                ColorExpr::Lit(rgba8(0xfb, 0xbf, 0x24, 0.12)),
            ),
            (
                ColorToken::CapabilityDegradedBorder,
                ColorExpr::Lit(rgba8(0xfb, 0xbf, 0x24, 0.28)),
            ),
            (
                ColorToken::CapabilityUnavailable,
                ColorExpr::Lit(rgba8(0xf8, 0x71, 0x71, 1.0)),
            ),
            (
                ColorToken::CapabilityUnavailableBg,
                ColorExpr::Lit(rgba8(0xf8, 0x71, 0x71, 0.12)),
            ),
            (
                ColorToken::CapabilityUnavailableBorder,
                ColorExpr::Lit(rgba8(0xf8, 0x71, 0x71, 0.28)),
            ),
            (
                ColorToken::OnSuccess,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 1.0)),
            ),
            (
                ColorToken::OnError,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 1.0)),
            ),
            (
                ColorToken::OnAccentStrong,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 1.0)),
            ),
            (
                ColorToken::NotConfiguredBg,
                ColorExpr::Lit(rgba8(0xe0, 0xe0, 0xe0, 0.22)),
            ),
            (
                ColorToken::NotConfiguredText,
                ColorExpr::Var(ColorToken::TextSubtle),
            ),
            (
                ColorToken::NotConfiguredLabel,
                ColorExpr::Var(ColorToken::TextMuted),
            ),
            (
                ColorToken::PipelineConnectorSuccess,
                ColorExpr::Mix(
                    &ColorExpr::Var(ColorToken::Success),
                    0.35,
                    &ColorExpr::Var(ColorToken::BorderStrong),
                ),
            ),
            (
                ColorToken::PipelineConnectorActive,
                ColorExpr::Mix(
                    &ColorExpr::Var(ColorToken::AccentStrong),
                    0.4,
                    &ColorExpr::Var(ColorToken::BorderStrong),
                ),
            ),
            (
                ColorToken::PipelineConnectorError,
                ColorExpr::Mix(
                    &ColorExpr::Var(ColorToken::Danger),
                    0.35,
                    &ColorExpr::Var(ColorToken::BorderStrong),
                ),
            ),
            (
                ColorToken::PipelineConnectorWaiting,
                ColorExpr::Mix(
                    &ColorExpr::Var(ColorToken::Warning),
                    0.4,
                    &ColorExpr::Var(ColorToken::BorderStrong),
                ),
            ),
            (
                ColorToken::DangerBg,
                ColorExpr::Lit(rgba8(0xf8, 0x71, 0x71, 0.08)),
            ),
            (
                ColorToken::DividerColor,
                ColorExpr::Lit(rgba8(0x94, 0xa3, 0xb8, 0.2)),
            ),
            (
                ColorToken::DashboardPillBg,
                ColorExpr::Lit(rgba8(0x3b, 0x82, 0xf6, 0.08)),
            ),
            (
                ColorToken::DashboardPillBorder,
                ColorExpr::Var(ColorToken::DividerColor),
            ),
            (
                ColorToken::DashboardKvRowBorder,
                ColorExpr::Lit(rgba8(0x94, 0xa3, 0xb8, 0.14)),
            ),
            (
                ColorToken::GradientProtonPanelTop08,
                ColorExpr::Lit(rgba8(0x3b, 0x82, 0xf6, 0.08)),
            ),
            (
                ColorToken::GradientProtonPanelTop06,
                ColorExpr::Lit(rgba8(0x3b, 0x82, 0xf6, 0.06)),
            ),
            (
                ColorToken::GradientProtonPanelBottom014,
                ColorExpr::Lit(rgba8(0x0f, 0x17, 0x2a, 0.14)),
            ),
            (
                ColorToken::GradientProtonPanelBottom012,
                ColorExpr::Lit(rgba8(0x0f, 0x17, 0x2a, 0.12)),
            ),
            (
                ColorToken::GradientProtonPanelBottom010,
                ColorExpr::Lit(rgba8(0x0f, 0x17, 0x2a, 0.1)),
            ),
            (
                ColorToken::ProtonManagerPanelBorder,
                ColorExpr::Lit(rgba8(0x94, 0xa3, 0xb8, 0.16)),
            ),
            (
                ColorToken::OfflineReady,
                ColorExpr::Lit(rgba8(0x4c, 0xaf, 0x50, 1.0)),
            ),
            (
                ColorToken::OfflinePartial,
                ColorExpr::Lit(rgba8(0xff, 0x98, 0x00, 1.0)),
            ),
            (
                ColorToken::OfflineNotReady,
                ColorExpr::Lit(rgba8(0xf4, 0x43, 0x36, 1.0)),
            ),
            (
                ColorToken::OfflineUnknown,
                ColorExpr::Lit(rgba8(0x9e, 0x9e, 0x9e, 1.0)),
            ),
            (
                ColorToken::CommunityCacheBorder,
                ColorExpr::Lit(rgba8(0x78, 0x78, 0x78, 0.35)),
            ),
            (
                ColorToken::CommunityCacheBg,
                ColorExpr::Lit(rgba8(0x78, 0x78, 0x78, 0.08)),
            ),
            (
                ColorToken::DiffAdd,
                ColorExpr::Lit(rgba8(0x4a, 0xde, 0x80, 1.0)),
            ),
            (
                ColorToken::DiffAddBg,
                ColorExpr::Lit(rgba8(0x4a, 0xde, 0x80, 0.07)),
            ),
            (
                ColorToken::DiffRemove,
                ColorExpr::Lit(rgba8(0xf8, 0x71, 0x71, 1.0)),
            ),
            (
                ColorToken::DiffRemoveBg,
                ColorExpr::Lit(rgba8(0xf8, 0x71, 0x71, 0.07)),
            ),
            (
                ColorToken::DiffMeta,
                ColorExpr::Lit(rgba8(0x7d, 0xd3, 0xfc, 1.0)),
            ),
            (ColorToken::Info, ColorExpr::Var(ColorToken::DiffMeta)),
            (
                ColorToken::ProtondbAccentBorder,
                ColorExpr::Lit(rgba8(0x4a, 0x7d, 0xb5, 0.5)),
            ),
            (
                ColorToken::ProtondbAccentBg08,
                ColorExpr::Lit(rgba8(0x4a, 0x7d, 0xb5, 0.08)),
            ),
            (
                ColorToken::ProtondbAccentBg14,
                ColorExpr::Lit(rgba8(0x4a, 0x7d, 0xb5, 0.14)),
            ),
            (
                ColorToken::AutosaveSavingBg,
                ColorExpr::Lit(rgba8(0xf5, 0xc5, 0x42, 0.14)),
            ),
            (
                ColorToken::AutosaveSavingBorder,
                ColorExpr::Lit(rgba8(0xf5, 0xc5, 0x42, 0.3)),
            ),
            (
                ColorToken::AutosaveSuccessBg,
                ColorExpr::Lit(rgba8(0x28, 0xc7, 0x6f, 0.16)),
            ),
            (
                ColorToken::AutosaveSuccessBorder,
                ColorExpr::Lit(rgba8(0x28, 0xc7, 0x6f, 0.3)),
            ),
            (
                ColorToken::AutosaveWarningBg,
                ColorExpr::Lit(rgba8(0xf5, 0xc5, 0x42, 0.14)),
            ),
            (
                ColorToken::AutosaveWarningBorder,
                ColorExpr::Lit(rgba8(0xf5, 0xc5, 0x42, 0.3)),
            ),
            (
                ColorToken::AutosaveErrorBg,
                ColorExpr::Lit(rgba8(0xff, 0x75, 0x8f, 0.14)),
            ),
            (
                ColorToken::AutosaveErrorBorder,
                ColorExpr::Lit(rgba8(0xff, 0x75, 0x8f, 0.3)),
            ),
            (
                ColorToken::SkeletonColorTo,
                ColorExpr::Var(ColorToken::BgElevated),
            ),
            (
                ColorToken::PaletteBorderOnDark,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 0.08)),
            ),
            (
                ColorToken::PaletteBgDark98,
                ColorExpr::Lit(rgba8(0x0d, 0x13, 0x22, 0.98)),
            ),
            (
                ColorToken::PaletteBgDark90,
                ColorExpr::Lit(rgba8(0x0d, 0x13, 0x22, 0.9)),
            ),
        ],
        lengths: &[
            (
                LengthToken::ProtonupCatalogProviderToggleGap,
                LengthExpr::Var(LengthToken::CustomEnvRowGap),
            ),
            (
                LengthToken::ProtonupCatalogProviderToggleMarginTop,
                LengthExpr::Px(6.0),
            ),
            (LengthToken::RadiusLg, LengthExpr::Px(20.0)),
            (LengthToken::RadiusMd, LengthExpr::Px(14.0)),
            (LengthToken::RadiusSm, LengthExpr::Px(10.0)),
            (LengthToken::TouchTargetMin, LengthExpr::Px(48.0)),
            (LengthToken::TouchTargetCompact, LengthExpr::Px(44.0)),
            (LengthToken::ButtonHeightCompact, LengthExpr::Px(44.0)),
            (LengthToken::SubtabMinHeight, LengthExpr::Px(44.0)),
            (LengthToken::SubtabPaddingInline, LengthExpr::Px(16.0)),
            (LengthToken::PanelPadding, LengthExpr::Px(20.0)),
            (LengthToken::CardPadding, LengthExpr::Px(28.0)),
            (LengthToken::SettingsGridGap, LengthExpr::Px(20.0)),
            (LengthToken::CommunityProfileGridMin, LengthExpr::Px(280.0)),
            (LengthToken::ConsoleDrawerHandleHeight, LengthExpr::Px(44.0)),
            (LengthToken::ContentConsoleGap, LengthExpr::Px(12.0)),
            (LengthToken::GridGap, LengthExpr::Px(20.0)),
            (LengthToken::LibraryCardWidth, LengthExpr::Px(190.0)),
            (LengthToken::LibraryCardFooterHeight, LengthExpr::Px(56.0)),
            (
                LengthToken::LibraryGridGap,
                LengthExpr::Var(LengthToken::GridGap),
            ),
            (LengthToken::CustomEnvRowsGap, LengthExpr::Px(12.0)),
            (LengthToken::CustomEnvRowGap, LengthExpr::Px(8.0)),
            (LengthToken::CustomEnvFieldsGap, LengthExpr::Px(10.0)),
            (LengthToken::CustomEnvAddMarginTop, LengthExpr::Px(12.0)),
            (LengthToken::PagePadding, LengthExpr::Px(32.0)),
            (LengthToken::ModalWidth, LengthExpr::Px(440.0)),
            (LengthToken::ModalMaxHeight, LengthExpr::Px(560.0)),
            (LengthToken::ModalOffset, LengthExpr::Px(32.0)),
            (LengthToken::ModalBodyGap, LengthExpr::Px(12.0)),
            (LengthToken::ModalBodyPaddingInline, LengthExpr::Px(20.0)),
            (LengthToken::ProtondbPanelGap, LengthExpr::Px(16.0)),
            (LengthToken::ProtondbPanelMarginTop, LengthExpr::Px(18.0)),
            (LengthToken::MediaSlotPreviewRadius, LengthExpr::Px(6.0)),
        ],
        durations: &[
            (DurationToken::TransitionFast, DurationExpr::Ms(140)),
            (DurationToken::TransitionStandard, DurationExpr::Ms(220)),
            (DurationToken::SkeletonDuration, DurationExpr::Ms(1800)),
        ],
        shadows: &[
            (
                ShadowToken::ProtonManagerHeaderShadow,
                ShadowExpr::Lit(ShadowLit {
                    x: 0.0,
                    y: 18.0,
                    blur: 36.0,
                    spread: 0.0,
                    color: rgba8(0x02, 0x06, 0x17, 0.16),
                }),
            ),
            (
                ShadowToken::Soft,
                ShadowExpr::Lit(ShadowLit {
                    x: 0.0,
                    y: 18.0,
                    blur: 40.0,
                    spread: 0.0,
                    color: rgba8(0x00, 0x00, 0x00, 0.32),
                }),
            ),
            (
                ShadowToken::Strong,
                ShadowExpr::Lit(ShadowLit {
                    x: 0.0,
                    y: 28.0,
                    blur: 70.0,
                    spread: 0.0,
                    color: rgba8(0x00, 0x00, 0x00, 0.42),
                }),
            ),
        ],
    },
    // @media (max-width: 1360px) { :root }
    Block {
        when: Condition {
            high_contrast: false,
            controller_mode: false,
            max_width: Some(1360),
            max_height: None,
        },
        colors: &[],
        lengths: &[
            (LengthToken::PagePadding, LengthExpr::Px(20.0)),
            (LengthToken::GridGap, LengthExpr::Px(16.0)),
        ],
        durations: &[],
        shadows: &[],
    },
    // @media (max-width: 900px) { :root }
    Block {
        when: Condition {
            high_contrast: false,
            controller_mode: false,
            max_width: Some(900),
            max_height: None,
        },
        colors: &[],
        lengths: &[
            (LengthToken::PagePadding, LengthExpr::Px(16.0)),
            (LengthToken::GridGap, LengthExpr::Px(14.0)),
        ],
        durations: &[],
        shadows: &[],
    },
    // @media (max-height: 820px) { :root }
    Block {
        when: Condition {
            high_contrast: false,
            controller_mode: false,
            max_width: None,
            max_height: Some(820),
        },
        colors: &[],
        lengths: &[
            (LengthToken::PagePadding, LengthExpr::Px(14.0)),
            (LengthToken::GridGap, LengthExpr::Px(12.0)),
            (LengthToken::TouchTargetMin, LengthExpr::Px(44.0)),
            (LengthToken::TouchTargetCompact, LengthExpr::Px(44.0)),
            (LengthToken::PanelPadding, LengthExpr::Px(16.0)),
            (LengthToken::CardPadding, LengthExpr::Px(20.0)),
        ],
        durations: &[],
        shadows: &[],
    },
    // :root[data-crosshook-theme='high-contrast']
    Block {
        when: Condition {
            high_contrast: true,
            controller_mode: false,
            max_width: None,
            max_height: None,
        },
        colors: &[
            (ColorToken::Bg, ColorExpr::Lit(rgba8(0x0b, 0x0c, 0x12, 1.0))),
            (
                ColorToken::BgElevated,
                ColorExpr::Lit(rgba8(0x10, 0x13, 0x22, 1.0)),
            ),
            (
                ColorToken::Surface,
                ColorExpr::Lit(rgba8(0x0f, 0x17, 0x2a, 1.0)),
            ),
            (
                ColorToken::SurfaceStrong,
                ColorExpr::Lit(rgba8(0x0a, 0x0f, 0x1c, 1.0)),
            ),
            (
                ColorToken::Border,
                ColorExpr::Lit(rgba8(0xe2, 0xe8, 0xf0, 1.0)),
            ),
            (
                ColorToken::BorderStrong,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 1.0)),
            ),
            (
                ColorToken::BorderMuted,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 0.4)),
            ),
            (
                ColorToken::Text,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 1.0)),
            ),
            (
                ColorToken::TextMuted,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 0.9)),
            ),
            (
                ColorToken::TextSubtle,
                ColorExpr::Lit(rgba8(0xe2, 0xe8, 0xf0, 0.8)),
            ),
            (
                ColorToken::Accent,
                ColorExpr::Lit(rgba8(0xfa, 0xcc, 0x15, 1.0)),
            ),
            (
                ColorToken::AccentStrong,
                ColorExpr::Lit(rgba8(0xf9, 0x73, 0x16, 1.0)),
            ),
            (
                ColorToken::AccentSoft,
                ColorExpr::Lit(rgba8(0xfa, 0xcc, 0x15, 0.35)),
            ),
            (ColorToken::AccentFill, ColorExpr::Var(ColorToken::Accent)),
            (
                ColorToken::AccentFillDeep,
                ColorExpr::Var(ColorToken::AccentStrong),
            ),
            (ColorToken::OnAccentFill, ColorExpr::Var(ColorToken::Bg)),
            (
                ColorToken::FocusRingInner,
                ColorExpr::Lit(rgba8(0xfa, 0xcc, 0x15, 0.4)),
            ),
            (
                ColorToken::Success,
                ColorExpr::Lit(rgba8(0x22, 0xd3, 0xee, 1.0)),
            ),
            (
                ColorToken::Warning,
                ColorExpr::Lit(rgba8(0xfa, 0xcc, 0x15, 1.0)),
            ),
            (
                ColorToken::Danger,
                ColorExpr::Lit(rgba8(0xfb, 0x71, 0x85, 1.0)),
            ),
            (
                ColorToken::DividerColor,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 0.36)),
            ),
            (
                ColorToken::DashboardPillBg,
                ColorExpr::Lit(rgba8(0xfa, 0xcc, 0x15, 0.14)),
            ),
            (
                ColorToken::DashboardPillBorder,
                ColorExpr::Var(ColorToken::DividerColor),
            ),
            (
                ColorToken::DashboardKvRowBorder,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 0.22)),
            ),
            (
                ColorToken::GradientProtonPanelTop08,
                ColorExpr::Lit(rgba8(0xfa, 0xcc, 0x15, 0.1)),
            ),
            (
                ColorToken::GradientProtonPanelTop06,
                ColorExpr::Lit(rgba8(0xfa, 0xcc, 0x15, 0.08)),
            ),
            (
                ColorToken::GradientProtonPanelBottom014,
                ColorExpr::Lit(rgba8(0x00, 0x00, 0x00, 0.35)),
            ),
            (
                ColorToken::GradientProtonPanelBottom012,
                ColorExpr::Lit(rgba8(0x00, 0x00, 0x00, 0.28)),
            ),
            (
                ColorToken::GradientProtonPanelBottom010,
                ColorExpr::Lit(rgba8(0x00, 0x00, 0x00, 0.22)),
            ),
            (
                ColorToken::ProtonManagerPanelBorder,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 0.45)),
            ),
            (
                ColorToken::NotConfiguredBg,
                ColorExpr::Lit(rgba8(0xff, 0xff, 0xff, 0.12)),
            ),
            (
                ColorToken::NotConfiguredText,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 0.9)),
            ),
            (
                ColorToken::NotConfiguredLabel,
                ColorExpr::Lit(rgba8(0xf8, 0xfa, 0xfc, 0.86)),
            ),
        ],
        lengths: &[],
        durations: &[],
        shadows: &[
            (
                ShadowToken::ProtonManagerHeaderShadow,
                ShadowExpr::Lit(ShadowLit {
                    x: 0.0,
                    y: 18.0,
                    blur: 36.0,
                    spread: 0.0,
                    color: rgba8(0x00, 0x00, 0x00, 0.55),
                }),
            ),
            (
                ShadowToken::Soft,
                ShadowExpr::Lit(ShadowLit {
                    x: 0.0,
                    y: 18.0,
                    blur: 40.0,
                    spread: 0.0,
                    color: rgba8(0x00, 0x00, 0x00, 0.52),
                }),
            ),
            (
                ShadowToken::Strong,
                ShadowExpr::Lit(ShadowLit {
                    x: 0.0,
                    y: 28.0,
                    blur: 70.0,
                    spread: 0.0,
                    color: rgba8(0x00, 0x00, 0x00, 0.6),
                }),
            ),
        ],
    },
    // :root[data-crosshook-controller-mode='true']
    Block {
        when: Condition {
            high_contrast: false,
            controller_mode: true,
            max_width: None,
            max_height: None,
        },
        colors: &[],
        lengths: &[
            (LengthToken::TouchTargetMin, LengthExpr::Px(56.0)),
            (LengthToken::TouchTargetCompact, LengthExpr::Px(44.0)),
            (LengthToken::SubtabMinHeight, LengthExpr::Px(48.0)),
            (LengthToken::SubtabPaddingInline, LengthExpr::Px(20.0)),
            (LengthToken::PanelPadding, LengthExpr::Px(24.0)),
            (LengthToken::CardPadding, LengthExpr::Px(32.0)),
            (LengthToken::SettingsGridGap, LengthExpr::Px(24.0)),
            (LengthToken::CommunityProfileGridMin, LengthExpr::Px(340.0)),
        ],
        durations: &[],
        shadows: &[],
    },
    // @media (max-height: 820px) { :root[data-crosshook-controller-mode='true'] }
    Block {
        when: Condition {
            high_contrast: false,
            controller_mode: true,
            max_width: None,
            max_height: Some(820),
        },
        colors: &[],
        lengths: &[
            (LengthToken::TouchTargetMin, LengthExpr::Px(50.0)),
            (LengthToken::TouchTargetCompact, LengthExpr::Px(38.0)),
        ],
        durations: &[],
        shadows: &[],
    },
];

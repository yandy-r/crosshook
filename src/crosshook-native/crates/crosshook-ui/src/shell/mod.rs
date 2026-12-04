//! The navigation shell (M1-19): routes, the sidebar, breakpoint-driven layout, the inspector,
//! the console drawer or status bar, page banners and in-app back/forward history.
//!
//! - [`route`]: the [`Route`] enum, its registration table and the gamepad route contract
//!   ([`GamepadRouteContract`], [`assert_zone_contract`]).
//! - [`layout`]: breakpoint buckets and the pure layout ([`ShellLayout`], [`Regions`]).
//! - [`history`]: [`NavHistory`], capped at 50 entries each way, runtime-only.
//! - [`actions`]: back/forward, gamepad B, skip to content and the sidebar toggle.
//! - [`view`]: the [`Shell`] root view.
//!
//! Nothing here calls the app: [`ShellHost`] brings in persistence and the Classic handoff.

pub mod actions;
pub(crate) mod commands;
pub mod history;
pub mod layout;
pub mod route;
pub mod view;

pub use history::{NavHistory, HISTORY_CAP};
pub use layout::{
    Bucket, ConsoleMode, LayoutKey, LayoutLimits, LayoutPrefs, Regions, ShellLayout, SidebarVariant,
};
pub use route::{
    assert_zone_contract, GamepadBackBehavior, GamepadRouteContract, Route, RouteInfo,
    SidebarSection, OPEN_CLASSIC_ID,
};
pub use view::{
    NoticeClosed, Shell, ShellHost, ShellLaunchHost, StartupNotice, SETUP_ALREADY_RUNNING,
};

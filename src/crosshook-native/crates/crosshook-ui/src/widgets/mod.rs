//! Banner widgets shared by surfaces (YAN-904, M3-12): the readiness nags
//! and the platform status strip. They render from the shell's
//! [`NagBoard`](crate::screens::nag_board::NagBoard) and never call the app.

pub(crate) mod nags;
pub(crate) mod platform_banner;

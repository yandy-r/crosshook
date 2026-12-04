mod git;
mod legacy_workspace;
mod runner;
mod store;
mod types;
mod utils;
mod validation;

#[cfg(test)]
mod async_tests;
#[cfg(test)]
mod test_runner;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod workspace_tests;

pub(crate) use legacy_workspace::pin_matches_head;
pub use runner::{GitInvocation, GitOutput, GitRunError, TapGitRunner};
pub use store::CommunityTapStore;
pub use types::{
    CommunityTapError, CommunityTapSubscription, CommunityTapSyncResult, CommunityTapSyncStatus,
    CommunityTapWorkspace,
};
pub(crate) use utils::slugify;
pub use validation::is_valid_git_sha;

use super::index;

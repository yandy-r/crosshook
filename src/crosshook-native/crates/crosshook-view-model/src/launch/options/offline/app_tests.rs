//! `app` feature: the readiness minimum mirrors core's.

use super::MIN_OFFLINE_READINESS_SCORE;

#[test]
fn min_offline_readiness_score_matches_core() {
    assert_eq!(
        MIN_OFFLINE_READINESS_SCORE,
        crosshook_core::offline::readiness::MIN_OFFLINE_READINESS_SCORE
    );
}

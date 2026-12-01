//! WCAG ratios, the opacity-then-tint search, extreme palettes, high
//! contrast, and the deterministic terminal.

use super::*;

fn grey(level: u8) -> Rgb {
    Rgb::new(level, level, level)
}

fn near(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 0.01
}

#[test]
fn luminance_uses_rec_709_primaries_not_bt_601() {
    assert_eq!(relative_luminance(Rgb::BLACK), 0.0);
    assert!(near(relative_luminance(Rgb::WHITE), 1.0));
    assert!(near(relative_luminance(Rgb::new(255, 0, 0)), 0.2126));
    assert!(near(relative_luminance(Rgb::new(0, 255, 0)), 0.7152));
    assert!(near(relative_luminance(Rgb::new(0, 0, 255)), 0.0722));
    // WCAG's reference luminance of #808080.
    assert!(near(relative_luminance(grey(128)), 0.2158));
    assert!(near(contrast_ratio(Rgb::BLACK, Rgb::WHITE), 21.0));
    assert_eq!(
        contrast_ratio(Rgb::WHITE, Rgb::BLACK),
        contrast_ratio(Rgb::BLACK, Rgb::WHITE)
    );
    assert_eq!(contrast_ratio(grey(77), grey(77)), 1.0);
}

#[test]
fn compositing_and_conversions_round_to_eight_bits() {
    assert_eq!(composite(Rgb::WHITE, Rgb::BLACK, 0.5), grey(128));
    assert_eq!(composite(grey(10), grey(200), 0.0), grey(10));
    assert_eq!(composite(grey(10), grey(200), 1.0), grey(200));
    assert_eq!(Rgb::from_hex(0x12_34_FF), Rgb::new(0x12, 0x34, 0xFF));
    assert_eq!(Rgb::default(), Rgb::BLACK);
}

#[test]
fn translucent_text_is_composited_before_its_ratio_is_measured() {
    let result = backdrop_contrast_with_text_alpha(
        Rgb::WHITE,
        Rgb::BLACK,
        Rgb::WHITE,
        Rgb::WHITE,
        0.5,
        0.5,
        false,
    );
    let effective = composite(result.composite, Rgb::WHITE, 0.5);
    assert_eq!(
        result.body_ratio,
        contrast_ratio(effective, result.composite)
    );
    assert_eq!(result.large_ratio, result.body_ratio);
    let opaque = backdrop_contrast(Rgb::WHITE, Rgb::BLACK, Rgb::WHITE, Rgb::WHITE, false);
    assert!(result.body_ratio < opaque.body_ratio);

    let invisible = backdrop_contrast_with_text_alpha(
        Rgb::WHITE,
        Rgb::BLACK,
        Rgb::WHITE,
        Rgb::WHITE,
        0.0,
        0.0,
        false,
    );
    assert_eq!(invisible.body_ratio, 1.0);
    assert_eq!(invisible.large_ratio, 1.0);
}

#[test]
fn a_passing_standard_scrim_keeps_classics_opacity_and_colour() {
    // Dark theme: background scrim, bright body text, subtle large text,
    // white (brightest) art.
    let (scrim, body, large) = (grey(18), grey(238), grey(170));
    let result = backdrop_contrast(Rgb::WHITE, scrim, body, large, false);
    assert_eq!(result.scrim, scrim);
    assert_eq!(result.alpha, STANDARD_SCRIM_ALPHA);
    assert_eq!(result.composite, grey(56));
    assert!(near(result.body_ratio, 10.106));
    assert!(near(result.large_ratio, 5.047));
    assert_eq!(result.body_ratio, contrast_ratio(body, result.composite));
    assert_eq!(result.large_ratio, contrast_ratio(large, result.composite));
    // Deterministic.
    assert_eq!(
        backdrop_contrast(Rgb::WHITE, scrim, body, large, false),
        result
    );
}

#[test]
fn opacity_rises_before_the_tint_changes() {
    // A mid-grey scrim under white art fails at 0.84 for white text and
    // passes at 0.96 with the scrim colour untouched.
    let (scrim, body, large) = (grey(110), Rgb::WHITE, grey(230));
    let result = backdrop_contrast(Rgb::WHITE, scrim, body, large, false);
    assert_eq!(result.scrim, scrim);
    assert_eq!(result.alpha, 0.96);
    assert_eq!(result.composite, grey(116));
    assert!(near(result.body_ratio, 4.674));
    assert!(near(result.large_ratio, 3.745));
    // A darker dominant colour needs less opacity: the standard scrim passes.
    let result = backdrop_contrast(grey(150), scrim, body, large, false);
    assert_eq!(result.alpha, 0.84);
    assert_eq!(result.scrim, scrim);
    assert_eq!(result.composite, grey(116));
}

#[test]
fn an_opaque_scrim_that_still_fails_moves_away_from_light_text() {
    // Scrim and text share a colour: nothing passes until the scrim is
    // tinted. Light-ish text goes toward black; step 13 (grey 24) still
    // fails at 4.496, step 14 (grey 16) is the first to pass.
    let result = backdrop_contrast(Rgb::WHITE, grey(128), grey(128), grey(128), false);
    assert_eq!(result.scrim, grey(16));
    assert_eq!(result.alpha, HIGH_CONTRAST_SCRIM_ALPHA);
    assert_eq!(result.composite, grey(16));
    assert!(near(result.body_ratio, 4.818));
    assert_eq!(result.large_ratio, result.body_ratio);
    // The dominant colour no longer matters once opaque.
    assert_eq!(
        backdrop_contrast(Rgb::BLACK, grey(128), grey(128), grey(128), false),
        result
    );
}

#[test]
fn a_light_scrim_moves_toward_white_for_dark_text() {
    let result = backdrop_contrast(grey(60), grey(20), grey(20), grey(60), false);
    assert_eq!(result.scrim, grey(137));
    assert_eq!(result.alpha, HIGH_CONTRAST_SCRIM_ALPHA);
    assert!(near(result.body_ratio, 5.266));
    assert!(near(result.large_ratio, 3.153));
}

#[test]
fn high_contrast_starts_opaque_and_skips_to_the_tint() {
    let (scrim, body, large) = (grey(18), grey(238), grey(170));
    let result = backdrop_contrast(Rgb::WHITE, scrim, body, large, true);
    assert_eq!(result.alpha, HIGH_CONTRAST_SCRIM_ALPHA);
    assert_eq!(result.scrim, scrim);
    assert_eq!(result.composite, scrim);
    assert_eq!(result.body_ratio, contrast_ratio(body, scrim));
    assert_eq!(result.large_ratio, contrast_ratio(large, scrim));
    // Failing at full opacity: straight to the tint, same answer as standard.
    let failing = backdrop_contrast(Rgb::WHITE, grey(128), grey(128), grey(128), true);
    assert_eq!(failing.scrim, grey(16));
    assert_eq!(failing.alpha, HIGH_CONTRAST_SCRIM_ALPHA);
}

#[test]
fn opposing_text_colours_end_at_the_extreme_for_the_body_text() {
    // White body text needs a dark scrim; a dark large text needs a light
    // one. No step satisfies both, so the search runs to the body's extreme
    // and reports both ratios honestly.
    let result = backdrop_contrast(grey(90), grey(128), Rgb::WHITE, grey(60), false);
    assert_eq!(result.scrim, Rgb::BLACK);
    assert_eq!(result.alpha, HIGH_CONTRAST_SCRIM_ALPHA);
    assert!(near(result.body_ratio, 21.0));
    assert!(near(result.large_ratio, 1.904));
    // The mirror image: dark body text ends at white.
    let result = backdrop_contrast(grey(90), grey(128), Rgb::BLACK, grey(200), false);
    assert_eq!(result.scrim, Rgb::WHITE);
    assert_eq!(result.alpha, HIGH_CONTRAST_SCRIM_ALPHA);
    assert!(near(result.body_ratio, 21.0));
    assert!(near(result.large_ratio, 1.673));
}

#[test]
fn every_palette_is_deterministic_and_reaches_body_contrast() {
    let greys = [0u8, 51, 102, 153, 204, 255];
    let mut checked = 0;
    for &high in &[false, true] {
        for scrim in (0..=255).step_by(17) {
            for &dominant in &greys {
                for &body in &greys {
                    for &large in &greys {
                        let (scrim, body, large) = (grey(scrim), grey(body), grey(large));
                        let result = backdrop_contrast(grey(dominant), scrim, body, large, high);
                        checked += 1;
                        assert_eq!(
                            backdrop_contrast(grey(dominant), scrim, body, large, high),
                            result,
                            "deterministic"
                        );
                        assert!(result.alpha >= STANDARD_SCRIM_ALPHA && result.alpha <= 1.0);
                        if high {
                            assert_eq!(result.alpha, HIGH_CONTRAST_SCRIM_ALPHA);
                        }
                        assert_eq!(
                            result.composite,
                            composite(grey(dominant), result.scrim, result.alpha)
                        );
                        assert_eq!(result.body_ratio, contrast_ratio(body, result.composite));
                        assert_eq!(result.large_ratio, contrast_ratio(large, result.composite));
                        // Some extreme always satisfies the body text, so the
                        // search always ends with the body passing.
                        assert!(result.body_ratio >= MIN_BODY_RATIO, "{result:?}");
                        // The search stops before its terminal only when both
                        // ratios pass; a failing large ratio means it ran to
                        // an extreme (no colour satisfies both texts).
                        if result.large_ratio < MIN_LARGE_RATIO {
                            assert!(
                                result.scrim == Rgb::BLACK || result.scrim == Rgb::WHITE,
                                "{result:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 2 * 16 * 6 * 6 * 6);
}

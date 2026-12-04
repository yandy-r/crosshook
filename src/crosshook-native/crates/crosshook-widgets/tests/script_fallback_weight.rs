//! YAN-3085: text in a script the UI font lacks (CJK) falls back to the platform's script
//! family at the nearest weight that family has, not to another family that happens to have
//! the exact weight.
//!
//! Static Noto Sans CJK ships 100, 300, 350, 400, 500, 700 and 900, but no 600. cosmic-text
//! 0.19 accepted only an exact weight (or a variable font) from a script-fallback family, so a
//! SemiBold (600) title fell through to its "any font" pass and drew CJK in Noto Serif CJK
//! SemiBold. The vendored cosmic-text (`third-party/cosmic-text`) takes the nearest weight of
//! the script family first. This drives cosmic-text's fallback iterator directly over a font
//! database that has that shape.

use std::sync::Arc;

use cosmic_text::fallback::FontFallbackIter;
use cosmic_text::fontdb::{self, Database, FaceInfo, Family, Language, Source, Stretch, Style};
use cosmic_text::{Attrs, Fallback, FontSystem, Weight};
use unicode_script::Script;

/// The UI family; it covers no CJK.
const UI: &str = "Test UI";
/// The platform's CJK script fallback, static, without a 600 face.
const SANS_CJK: &str = "Test Sans CJK";
/// Another CJK family with a 600 face, which the "any font" pass would pick.
const SERIF_CJK: &str = "Test Serif CJK";

/// Any parseable face: the fallback order never reads glyph coverage.
const FACE_DATA: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");

/// The fallback lists of a platform whose CJK script fallback is [`SANS_CJK`].
struct CjkFallback;

impl Fallback for CjkFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &[]
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }

    fn script_fallback(&self, script: Script, _locale: &str) -> &[&'static str] {
        match script {
            Script::Han => &[SANS_CJK],
            _ => &[],
        }
    }
}

fn face(family: &str, weight: u16) -> FaceInfo {
    styled_face(family, weight, Style::Normal)
}

fn styled_face(family: &str, weight: u16, style: Style) -> FaceInfo {
    FaceInfo {
        id: fontdb::ID::dummy(),
        source: Source::Binary(Arc::new(FACE_DATA)),
        index: 0,
        families: vec![(family.to_string(), Language::English_UnitedStates)],
        post_script_name: format!("{}-{weight}-{style:?}", family.replace(' ', "")),
        style,
        weight: fontdb::Weight(weight),
        stretch: Stretch::Normal,
        monospaced: false,
    }
}

/// A font system holding the UI family at `ui_weight`, [`SANS_CJK`] at `sans_weights` and
/// [`SERIF_CJK`] at 600.
fn font_system(ui_weight: u16, sans_weights: &[u16]) -> FontSystem {
    let mut db = Database::new();
    db.push_face_info(face(UI, ui_weight));
    for &weight in sans_weights {
        db.push_face_info(face(SANS_CJK, weight));
    }
    db.push_face_info(face(SERIF_CJK, 600));
    FontSystem::new_with_locale_and_db_and_fallback("en-US".into(), db, CjkFallback)
}

/// The family and weight of the first face the fallback iterator offers for a Han word at
/// `weight` that is not the UI family itself.
fn first_cjk_fallback(font_system: &mut FontSystem, weight: u16) -> (String, u16) {
    let attrs = Attrs::new().family(Family::Name(UI)).weight(Weight(weight));
    let keys = font_system.get_font_matches(&attrs);
    let ui = Family::Name(UI);
    let defaults = [&ui];
    let ids: Vec<fontdb::ID> = FontFallbackIter::new(
        font_system,
        &keys,
        &defaults,
        &[Script::Han],
        "漢字",
        Weight(weight),
    )
    .map(|font| font.id())
    .collect();
    ids.into_iter()
        .map(|id| {
            let face = font_system.db().face(id).expect("face");
            (face.families[0].0.clone(), face.weight.0)
        })
        .find(|(family, _)| family != UI)
        .expect("a CJK fallback")
}

/// The reported case: SemiBold CJK falls back to the sans family's nearest weight. 500 and 700
/// are equally near; the lighter one wins the tie.
#[test]
fn semibold_cjk_falls_back_to_the_nearest_sans_weight() {
    let mut fs = font_system(600, &[100, 300, 350, 400, 500, 700, 900]);
    assert_eq!(
        first_cjk_fallback(&mut fs, 600),
        (SANS_CJK.to_string(), 500)
    );
}

/// An exact weight in the script family still wins.
#[test]
fn an_exact_script_family_weight_still_wins() {
    let mut fs = font_system(700, &[400, 500, 700]);
    assert_eq!(
        first_cjk_fallback(&mut fs, 700),
        (SANS_CJK.to_string(), 700)
    );
}

/// The nearest weight is taken from the script family even when it is far from the request.
#[test]
fn a_single_weight_script_family_is_used_at_any_weight() {
    let mut fs = font_system(600, &[400]);
    assert_eq!(
        first_cjk_fallback(&mut fs, 600),
        (SANS_CJK.to_string(), 400)
    );
}

/// The requested style beats a nearer weight in the other style: upright text never draws in
/// an italic fallback face because that face's weight is closer.
#[test]
fn the_requested_style_beats_a_nearer_weight() {
    let mut db = Database::new();
    db.push_face_info(face(UI, 700));
    db.push_face_info(face(SANS_CJK, 400));
    db.push_face_info(styled_face(SANS_CJK, 600, Style::Italic));
    db.push_face_info(face(SERIF_CJK, 700));
    let mut fs = FontSystem::new_with_locale_and_db_and_fallback("en-US".into(), db, CjkFallback);
    assert_eq!(
        first_cjk_fallback(&mut fs, 700),
        (SANS_CJK.to_string(), 400)
    );
}

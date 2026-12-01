//! The legacy review rows, without I/O.

use super::*;

#[test]
fn review_rows_name_what_the_import_creates_in_classic_labels() {
    let mut profile = GameProfile::default();
    profile.game.executable_path = "/games/er/eldenring.exe".into();
    profile.trainer.path = "/trainers/er.exe".into();
    profile.launch.method = "proton_run".into();
    profile.steam.app_id = "1245620".into();
    assert_eq!(
        review_rows("elden-ring", &profile),
        [
            ("Profile name", "elden-ring"),
            ("Executable", "/games/er/eldenring.exe"),
            ("Trainer", "/trainers/er.exe"),
            ("Runner", "proton_run"),
            ("Steam app", "1245620"),
        ]
        .map(|(l, v)| (l.to_owned(), v.to_owned()))
    );
}

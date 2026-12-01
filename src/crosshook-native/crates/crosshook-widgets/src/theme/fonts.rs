//! Embedded fonts: Inter for the UI and JetBrains Mono for monospace (SIL OFL 1.1).
//!
//! Classic's CSS stack falls back to the runtime's `system-ui`, so its text changes between the
//! GNOME and freedesktop runtimes. The native UI embeds its faces instead and names them
//! explicitly, so text looks the same everywhere. The faces are static (gpui's Linux text system
//! picks a face by weight and loads variable fonts only at their default instance) and subset
//! to Latin, Greek, Cyrillic and common symbols by `scripts/gen-theme-fonts.sh`; CJK and emoji
//! come from the system's fontconfig fallback. Licences: `packaging/licenses/`.

use std::borrow::Cow;

/// The UI font family.
pub const UI_FAMILY: &str = "Inter";
/// The monospace font family.
pub const MONO_FAMILY: &str = "JetBrains Mono";

/// One embedded face.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedFace {
    pub family: &'static str,
    /// The OpenType weight class (`OS/2.usWeightClass`).
    pub weight: u16,
    pub file: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! face {
    ($family:expr, $weight:expr, $file:literal) => {
        EmbeddedFace {
            family: $family,
            weight: $weight,
            file: $file,
            bytes: include_bytes!(concat!("../../assets/fonts/", $file)),
        }
    };
}

/// Every embedded face.
pub const FACES: [EmbeddedFace; 6] = [
    face!(UI_FAMILY, 400, "Inter-Regular.ttf"),
    face!(UI_FAMILY, 500, "Inter-Medium.ttf"),
    face!(UI_FAMILY, 600, "Inter-SemiBold.ttf"),
    face!(UI_FAMILY, 700, "Inter-Bold.ttf"),
    face!(MONO_FAMILY, 400, "JetBrainsMono-Regular.ttf"),
    face!(MONO_FAMILY, 700, "JetBrainsMono-Bold.ttf"),
];

/// Adds every embedded face to gpui's text system. Call once at startup, before the first
/// window draws text.
pub fn register(cx: &gpui::App) -> gpui::Result<()> {
    cx.text_system()
        .add_fonts(FACES.iter().map(|face| Cow::Borrowed(face.bytes)).collect())
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fmt::Write as _};

    use sha2::{Digest as _, Sha256};

    use super::*;

    /// Size budget for the embedded faces; they ship in a binary that is already over G10 (the
    /// size gate: binary ≤ 25 MB, bundle ≤ 12 MB; `docs/internal/bench/README.md` and
    /// `docs/research/native-ui-migration/README.md` § 9.2).
    const BUDGET_BYTES: usize = 1024 * 1024;

    fn be16(bytes: &[u8], at: usize) -> usize {
        u16::from_be_bytes([bytes[at], bytes[at + 1]]) as usize
    }

    fn be32(bytes: &[u8], at: usize) -> usize {
        u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
    }

    /// The offset of table `tag` in a TrueType file.
    fn table(bytes: &[u8], tag: &[u8; 4]) -> usize {
        let count = be16(bytes, 4);
        (0..count)
            .map(|i| 12 + i * 16)
            .find(|&rec| &bytes[rec..rec + 4] == tag)
            .map(|rec| be32(bytes, rec + 8))
            .unwrap_or_else(|| panic!("no {} table", String::from_utf8_lossy(tag)))
    }

    /// The family a font database groups this face under: the typographic family (name id 16)
    /// when present, else the legacy family (id 1). Without id 16, Medium and SemiBold would
    /// register as their own families ("Inter Medium") and weight lookups would miss them.
    fn family(bytes: &[u8]) -> String {
        name_record(bytes, 16).unwrap_or_else(|| name_record(bytes, 1).expect("no family name"))
    }

    /// The Windows/Unicode (UTF-16BE) string for `wanted` in the `name` table.
    fn name_record(bytes: &[u8], wanted: usize) -> Option<String> {
        let name = table(bytes, b"name");
        let strings = name + be16(bytes, name + 4);
        for i in 0..be16(bytes, name + 2) {
            let rec = name + 6 + i * 12;
            let (platform, name_id) = (be16(bytes, rec), be16(bytes, rec + 6));
            if platform == 3 && name_id == wanted {
                let (len, off) = (be16(bytes, rec + 8), be16(bytes, rec + 10));
                let units: Vec<u16> = bytes[strings + off..strings + off + len]
                    .chunks(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                return Some(String::from_utf16(&units).unwrap());
            }
        }
        None
    }

    #[test]
    fn faces_carry_the_family_and_weight_they_are_registered_as() {
        for face in FACES {
            assert_eq!(
                &face.bytes[0..4],
                &[0, 1, 0, 0],
                "{} is not TrueType",
                face.file
            );
            assert_eq!(family(face.bytes), face.family, "{}", face.file);
            let os2 = table(face.bytes, b"OS/2");
            assert_eq!(
                be16(face.bytes, os2 + 4),
                face.weight as usize,
                "{}",
                face.file
            );
        }
    }

    #[test]
    fn faces_match_the_committed_sha256sums() {
        let manifest = include_str!("../../assets/fonts/SHA256SUMS");
        let mut expected = BTreeMap::new();
        for line in manifest.lines() {
            let (hash, file) = line.split_once("  ").expect("malformed SHA256SUMS line");
            assert_eq!(hash.len(), 64, "invalid SHA-256 for {file}");
            assert!(
                hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "invalid SHA-256 for {file}"
            );
            assert!(expected.insert(file, hash).is_none(), "duplicate {file}");
        }
        assert_eq!(expected.len(), FACES.len(), "incomplete SHA256SUMS");

        for face in FACES {
            let digest = Sha256::digest(face.bytes);
            let mut actual = String::with_capacity(digest.len() * 2);
            for byte in digest {
                let _ = write!(actual, "{byte:02x}");
            }
            let expected_hash = expected
                .remove(face.file)
                .unwrap_or_else(|| panic!("{} is missing from SHA256SUMS", face.file));
            assert_eq!(
                actual, expected_hash,
                "{} changed without updating SHA256SUMS; rerun ./scripts/gen-theme-fonts.sh and review both changes",
                face.file
            );
        }
        assert!(
            expected.is_empty(),
            "unexpected SHA256SUMS entries: {expected:?}"
        );
    }

    #[test]
    fn faces_stay_within_the_size_budget() {
        let total: usize = FACES.iter().map(|face| face.bytes.len()).sum();
        assert!(total <= BUDGET_BYTES, "embedded fonts are {total} bytes");
    }

    #[test]
    fn licences_are_recorded() {
        let licences = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../packaging/licenses/"
        );
        for file in ["Inter-OFL.txt", "JetBrains-Mono-OFL.txt"] {
            let text = std::fs::read_to_string(format!("{licences}{file}")).unwrap();
            assert!(
                text.contains("SIL Open Font License, Version 1.1"),
                "{file}"
            );
        }
    }

    /// `register` on the `#[gpui::test]` context's text system. That system is gpui's
    /// `NoopTextSystem`: it accepts every font and lists none, so this proves only that the
    /// call succeeds; the family check below needs a real text system.
    #[gpui::test]
    fn register_succeeds_on_the_test_context(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| register(cx)).expect("register");
    }

    /// `register` on a real text system: Linux's, built headless, so it needs no display. The
    /// real loader parses every embedded face, and both families are listed afterwards. (A host
    /// with these families installed system-wide lists them before `register` too; a host with
    /// no font configuration lists nothing at all, and then only the load is proven.)
    #[cfg(target_os = "linux")]
    #[test]
    fn register_adds_both_families_to_a_real_text_system() {
        let cx = gpui::TestAppContext::build_with_text_system(
            gpui::TestDispatcher::new(0),
            None,
            gpui_platform::current_platform(true).text_system(),
        );
        cx.update(|cx| register(cx)).expect("register");
        let names = cx.text_system().all_font_names();
        if names.is_empty() {
            eprintln!("no system font configuration: skipping the family check");
            return;
        }
        for family in [UI_FAMILY, MONO_FAMILY] {
            assert!(
                names.iter().any(|name| name == family),
                "{family} is not registered: {names:?}"
            );
        }
    }
}

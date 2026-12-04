//! Proton directory names that end in an architecture suffix, such as current
//! GE-Proton releases (`GE-Proton11-15-x86_64`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::proton::{extract_proton_family, extract_version_segments, find_best_replacement};
use crate::steam::proton::normalize_alias;
use crate::steam::ProtonInstall;

fn install(name: &str) -> ProtonInstall {
    ProtonInstall {
        name: name.to_string(),
        path: PathBuf::from(format!("/compat/{name}/proton")),
        is_official: false,
        aliases: vec![name.to_string()],
        normalized_aliases: normalize_alias(name).into_iter().collect::<BTreeSet<_>>(),
    }
}

#[test]
fn family_ignores_arch_suffix() {
    for name in [
        "GE-Proton11-15-x86_64",
        "GE-Proton11-15_x86_64",
        "GE-Proton11-15-amd64",
        "GE-Proton11-15-aarch64",
        "GE-Proton11-15-ARM64",
    ] {
        assert_eq!(
            extract_proton_family(name),
            Some("geproton".to_string()),
            "{name}"
        );
    }
}

#[test]
fn version_ignores_arch_suffix() {
    assert_eq!(
        extract_version_segments("GE-Proton11-15-x86_64"),
        vec![11u32, 15]
    );
    assert_eq!(
        extract_version_segments("GE-Proton9-7-arm64"),
        vec![9u32, 7]
    );
}

#[test]
fn arch_like_text_inside_the_name_is_kept() {
    assert_eq!(
        extract_version_segments("Proton-x86_64-9.0"),
        vec![86u32, 64, 9, 0]
    );
}

#[test]
fn unsuffixed_stale_build_is_offered_a_suffixed_newer_major() {
    let installed = vec![install("GE-Proton11-15-x86_64")];
    let (tool, confidence, crosses_major) =
        find_best_replacement("GE-Proton10-34", &installed).expect("a replacement");
    assert_eq!(tool.name, "GE-Proton11-15-x86_64");
    assert!((confidence - 0.75).abs() < f64::EPSILON);
    assert!(crosses_major);
}

#[test]
fn suffixed_stale_build_is_offered_a_suffixed_newer_build() {
    let installed = vec![
        install("GE-Proton11-15-x86_64"),
        install("GE-Proton11-16-x86_64"),
    ];
    let (tool, confidence, crosses_major) =
        find_best_replacement("GE-Proton11-10-x86_64", &installed).expect("a replacement");
    assert_eq!(tool.name, "GE-Proton11-16-x86_64");
    assert!((confidence - 0.9).abs() < f64::EPSILON);
    assert!(!crosses_major);
}

#[test]
fn same_build_with_and_without_suffix_is_not_a_replacement() {
    let installed = vec![install("GE-Proton11-15-x86_64")];
    assert!(find_best_replacement("GE-Proton11-15", &installed).is_none());
}

//! Proton directory names that end in `-x86_64`, such as current GE-Proton
//! releases (`GE-Proton11-15-x86_64`).

use super::proton::{extract_proton_family, extract_version_segments, find_best_replacement};
use super::tests::make_install;
use crate::steam::ProtonInstall;

fn install(name: &str) -> ProtonInstall {
    make_install(name, &format!("/compat/{name}/proton"), false)
}

#[test]
fn family_ignores_x86_64_suffix() {
    for name in ["GE-Proton11-15-x86_64", "GE-Proton11-15-X86_64"] {
        assert_eq!(
            extract_proton_family(name),
            Some("geproton".to_string()),
            "{name}"
        );
    }
}

#[test]
fn version_ignores_x86_64_suffix() {
    assert_eq!(
        extract_version_segments("GE-Proton11-15-x86_64"),
        vec![11u32, 15]
    );
}

#[test]
fn suffix_is_kept_when_it_is_not_a_trailing_dash_suffix() {
    // Inside the name, without the dash, or the whole name: left as is.
    assert_eq!(
        extract_version_segments("Proton-x86_64-9.0"),
        vec![86u32, 64, 9, 0]
    );
    assert_eq!(
        extract_version_segments("GE-Proton11-15x86_64"),
        vec![11u32, 15, 86, 64]
    );
    assert_eq!(extract_version_segments("-x86_64"), vec![86u32, 64]);
    assert_eq!(extract_proton_family("-x86_64"), Some("x".to_string()));
}

#[test]
fn multibyte_names_do_not_panic() {
    assert_eq!(extract_version_segments("Prötön-9-x86_64"), vec![9u32]);
    assert_eq!(extract_version_segments("é"), Vec::<u32>::new());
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
fn same_build_reinstalled_with_the_suffix_is_offered() {
    let installed = vec![install("GE-Proton11-15-x86_64")];
    let (tool, confidence, crosses_major) =
        find_best_replacement("GE-Proton11-15", &installed).expect("a replacement");
    assert_eq!(tool.name, "GE-Proton11-15-x86_64");
    assert!((confidence - 0.9).abs() < f64::EPSILON);
    assert!(!crosses_major);
}

#[test]
fn the_stale_directory_name_itself_is_never_offered() {
    let installed = vec![install("GE-Proton11-15-x86_64")];
    assert!(find_best_replacement("GE-Proton11-15-x86_64", &installed).is_none());
}

#[test]
fn equal_versions_pick_the_same_name_regardless_of_discovery_order() {
    let a = install("GE-Proton11-15");
    let b = install("GE-Proton11-15-x86_64");
    let first = find_best_replacement("GE-Proton11-10", &[a.clone(), b.clone()]);
    let second = find_best_replacement("GE-Proton11-10", &[b, a]);
    assert_eq!(first.expect("a replacement").0.name, "GE-Proton11-15");
    assert_eq!(second.expect("a replacement").0.name, "GE-Proton11-15");
}

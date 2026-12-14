use super::*;

const TABS: [(&str, &str); 6] = [
    ("overview", "Overview"),
    ("profiles", "Profiles"),
    ("launch-options", "Launch options"),
    ("trainer", "Trainer"),
    ("history", "History"),
    ("compatibility", "Compatibility"),
];

const TAB_IDS: [(&str, bool); 10] = [
    ("overview", true),
    ("profiles", true),
    ("launch-options", true),
    ("trainer", true),
    ("history", true),
    ("compatibility", true),
    ("Overview", false),
    (" trainer", false),
    ("launch_options", false),
    ("", false),
];

const DISPLAY_PATHS: [(Option<&str>, &str); 5] = [
    (None, "Not set"),
    (Some(""), "Not set"),
    (Some("   "), "Not set"),
    (Some(" /games/quest "), "/games/quest"),
    (Some("/x"), "/x"),
];

const HERO_IMAGES: [(HeroImageInputs<'static>, HeroImage<'static>); 11] = [
    (
        HeroImageInputs {
            custom_bg_path: Some("/art/bg.png"),
            bg: ImageSource {
                url: Some("bg"),
                loading: false,
            },
            hero: ImageSource {
                url: Some("hero"),
                loading: false,
            },
            header_image: Some("h"),
            meta_loading: false,
        },
        HeroImage {
            url: Some("bg"),
            show_skeleton: false,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: Some("/art/bg.png"),
            bg: ImageSource {
                url: None,
                loading: true,
            },
            hero: ImageSource {
                url: Some("hero"),
                loading: false,
            },
            header_image: Some("h"),
            meta_loading: false,
        },
        HeroImage {
            url: None,
            show_skeleton: true,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: Some("/art/bg.png"),
            bg: ImageSource {
                url: None,
                loading: false,
            },
            hero: ImageSource {
                url: Some("hero"),
                loading: false,
            },
            header_image: Some("h"),
            meta_loading: false,
        },
        HeroImage {
            url: Some("hero"),
            show_skeleton: false,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: Some("  "),
            bg: ImageSource {
                url: None,
                loading: true,
            },
            hero: ImageSource {
                url: Some("hero"),
                loading: false,
            },
            header_image: Some("h"),
            meta_loading: false,
        },
        HeroImage {
            url: None,
            show_skeleton: true,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: None,
            bg: ImageSource {
                url: Some("bg"),
                loading: false,
            },
            hero: ImageSource {
                url: Some("hero"),
                loading: false,
            },
            header_image: Some("h"),
            meta_loading: false,
        },
        HeroImage {
            url: Some("bg"),
            show_skeleton: false,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: None,
            bg: ImageSource {
                url: None,
                loading: false,
            },
            hero: ImageSource {
                url: None,
                loading: true,
            },
            header_image: Some("h"),
            meta_loading: false,
        },
        HeroImage {
            url: None,
            show_skeleton: true,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: None,
            bg: ImageSource {
                url: None,
                loading: false,
            },
            hero: ImageSource {
                url: Some("hero"),
                loading: false,
            },
            header_image: Some("h"),
            meta_loading: true,
        },
        HeroImage {
            url: Some("hero"),
            show_skeleton: false,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: None,
            bg: ImageSource {
                url: None,
                loading: false,
            },
            hero: ImageSource {
                url: None,
                loading: false,
            },
            header_image: Some("h"),
            meta_loading: true,
        },
        HeroImage {
            url: None,
            show_skeleton: true,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: None,
            bg: ImageSource {
                url: None,
                loading: false,
            },
            hero: ImageSource {
                url: None,
                loading: false,
            },
            header_image: Some("h"),
            meta_loading: false,
        },
        HeroImage {
            url: Some("h"),
            show_skeleton: false,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: None,
            bg: ImageSource {
                url: Some(""),
                loading: false,
            },
            hero: ImageSource {
                url: Some(""),
                loading: false,
            },
            header_image: Some(""),
            meta_loading: false,
        },
        HeroImage {
            url: None,
            show_skeleton: false,
        },
    ),
    (
        HeroImageInputs {
            custom_bg_path: None,
            bg: ImageSource {
                url: None,
                loading: false,
            },
            hero: ImageSource {
                url: None,
                loading: false,
            },
            header_image: None,
            meta_loading: false,
        },
        HeroImage {
            url: None,
            show_skeleton: false,
        },
    ),
];

#[test]
fn tabs_have_the_display_order_ids_and_labels() {
    let got: Vec<_> = HeroTab::ALL.iter().map(|t| (t.id(), t.label())).collect();
    assert_eq!(got, TABS);
    assert_eq!(HeroTab::default(), HeroTab::Overview);
}

#[test]
fn tab_id_parsing_is_exact() {
    for (id, valid) in TAB_IDS {
        assert_eq!(HeroTab::from_id(id).is_some(), valid, "id {id:?}");
    }
    for tab in HeroTab::ALL {
        assert_eq!(HeroTab::from_id(tab.id()), Some(tab));
    }
}

#[test]
fn display_path_trims_and_falls_back_to_not_set() {
    for (value, expected) in DISPLAY_PATHS {
        assert_eq!(display_path(value), expected, "value {value:?}");
    }
}

#[test]
fn hero_image_follows_source_precedence() {
    for (i, (input, expected)) in HERO_IMAGES.iter().enumerate() {
        assert_eq!(resolve_hero_image(input), *expected, "hero image case {i}");
    }
}

const METHODS: [LaunchMethod; 3] = [
    LaunchMethod::Native,
    LaunchMethod::ProtonRun,
    LaunchMethod::SteamApplaunch,
];

#[test]
fn every_method_shows_all_tabs_with_or_without_trainer() {
    for method in METHODS {
        for has_trainer in [false, true] {
            assert_eq!(
                visible_tabs(method, has_trainer),
                HeroTab::ALL,
                "{method:?} trainer={has_trainer}"
            );
        }
    }
}

#[test]
fn resolve_falls_back_to_overview() {
    for method in METHODS {
        for has_trainer in [false, true] {
            assert_eq!(
                HeroTab::resolve(None, method, has_trainer),
                HeroTab::Overview
            );
            assert_eq!(
                HeroTab::resolve(Some("nope"), method, has_trainer),
                HeroTab::Overview
            );
            assert_eq!(
                HeroTab::resolve(Some("Trainer"), method, has_trainer),
                HeroTab::Overview
            );
            assert_eq!(
                HeroTab::resolve(Some("trainer"), method, has_trainer),
                HeroTab::Trainer
            );
            assert_eq!(
                HeroTab::resolve(Some("launch-options"), method, has_trainer),
                HeroTab::LaunchOptions
            );
        }
    }
}

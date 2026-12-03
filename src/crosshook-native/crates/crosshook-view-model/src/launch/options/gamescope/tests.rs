use super::*;

fn on() -> GamescopeRecord {
    GamescopeRecord {
        enabled: true,
        ..GamescopeRecord::default()
    }
}

#[test]
fn the_resolution_presets_are_classics_in_order() {
    let labels: Vec<&str> = RESOLUTION_PRESETS.iter().map(|p| p.label).collect();
    assert_eq!(
        labels,
        [
            "800 x 400",
            "1280 x 720 (720p)",
            "1920 x 1080 (1080p)",
            "1920 x 1200 (WUXGA)",
            "2560 x 1440 (1440p)",
            "2560 x 1600 (WQXGA)",
            "3440 x 1440 (UW 1440p)",
            "3840 x 2160 (4K)",
        ]
    );
    for preset in &RESOLUTION_PRESETS {
        assert_eq!(preset.value, format!("{}x{}", preset.width, preset.height));
        assert_eq!(resolution_preset(preset.value), Some(preset));
    }
    assert_eq!(resolution_preset(""), None);
    assert_eq!(resolution_preset("1x1"), None);
}

#[test]
fn a_resolution_matches_a_preset_only_with_both_sides_set() {
    assert_eq!(
        match_resolution_preset(Some(1920), Some(1080)).map(|p| p.value),
        Some("1920x1080")
    );
    assert_eq!(match_resolution_preset(Some(1920), None), None);
    assert_eq!(match_resolution_preset(None, Some(1080)), None);
    assert_eq!(match_resolution_preset(Some(1080), Some(1920)), None);
}

#[test]
fn every_preset_applies_then_detects_on_its_own_target() {
    for target in ResolutionTarget::ALL {
        for preset in &RESOLUTION_PRESETS {
            let record = on().with_resolution_preset(target, preset.value);
            assert_eq!(
                record.resolution(target),
                (Some(preset.width), Some(preset.height))
            );
            assert_eq!(record.resolution_preset(target), Some(preset));
            let other = match target {
                ResolutionTarget::Internal => ResolutionTarget::Output,
                ResolutionTarget::Output => ResolutionTarget::Internal,
            };
            assert_eq!(record.resolution(other), (None, None), "{target:?}");
            assert!(record.enabled);
        }
    }
}

#[test]
fn custom_clears_both_sides_as_classic_does() {
    let record = on().with_resolution_preset(ResolutionTarget::Output, "2560x1440");
    let custom = record.with_resolution_preset(ResolutionTarget::Output, "");
    assert_eq!(custom.resolution(ResolutionTarget::Output), (None, None));
    // A size off the list is Custom without being cleared.
    let odd = on().with_number(GamescopeNumber::InternalWidth, Some(1000));
    let odd = odd.with_number(GamescopeNumber::InternalHeight, Some(500));
    assert_eq!(odd.resolution_preset(ResolutionTarget::Internal), None);
    assert_eq!(
        odd.resolution(ResolutionTarget::Internal),
        (Some(1000), Some(500))
    );
}

#[test]
fn fullscreen_and_borderless_exclude_each_other() {
    let full = on().with_flag(GamescopeFlag::Fullscreen, true);
    assert!(full.fullscreen && !full.borderless);
    let borderless = full.with_flag(GamescopeFlag::Borderless, true);
    assert!(borderless.borderless && !borderless.fullscreen);
    let back = borderless.with_flag(GamescopeFlag::Fullscreen, true);
    assert!(back.fullscreen && !back.borderless);
    // Unchecking one leaves the other as it was.
    let none = back.with_flag(GamescopeFlag::Fullscreen, false);
    assert!(!none.fullscreen && !none.borderless);
    let kept = borderless.with_flag(GamescopeFlag::Fullscreen, false);
    assert!(kept.borderless && !kept.fullscreen);
}

#[test]
fn the_other_flags_toggle_only_themselves() {
    for flag in [
        GamescopeFlag::GrabCursor,
        GamescopeFlag::ForceGrabCursor,
        GamescopeFlag::Hdr,
        GamescopeFlag::AllowNested,
    ] {
        let next = on().with_flag(flag, true);
        assert!(next.flag(flag), "{flag:?}");
        assert_eq!(next.with_flag(flag, false), on(), "{flag:?}");
        assert_eq!(flag.hint(), None);
    }
    let labels: Vec<&str> = GamescopeFlag::DISPLAY.iter().map(|f| f.label()).collect();
    assert_eq!(
        labels,
        [
            "Fullscreen",
            "Borderless",
            "Grab cursor",
            "Force grab cursor"
        ]
    );
    assert_eq!(GamescopeFlag::Fullscreen.hint(), Some("-f"));
    assert_eq!(GamescopeFlag::Borderless.hint(), Some("-b"));
    assert_eq!(GamescopeFlag::Hdr.label(), "Enable HDR");
    assert_eq!(GamescopeFlag::AllowNested.label(), "Allow nested sessions");
}

#[test]
fn a_non_fsr_filter_clears_the_sharpness_and_fsr_keeps_it() {
    let fsr = on()
        .with_filter(Some(GamescopeFilter::Fsr))
        .with_number(GamescopeNumber::FsrSharpness, Some(7));
    assert!(fsr.is_fsr());
    assert_eq!(fsr.fsr_sharpness, Some(7));
    assert_eq!(
        fsr.with_filter(Some(GamescopeFilter::Fsr)).fsr_sharpness,
        Some(7)
    );
    for filter in [
        None,
        Some(GamescopeFilter::Nis),
        Some(GamescopeFilter::Linear),
        Some(GamescopeFilter::Nearest),
        Some(GamescopeFilter::Pixel),
    ] {
        let next = fsr.with_filter(filter);
        assert_eq!(next.upscale_filter, filter);
        assert_eq!(next.fsr_sharpness, None, "{filter:?}");
        assert!(!next.is_fsr());
    }
    let labels: Vec<&str> = GamescopeFilter::ALL.iter().map(|f| f.label()).collect();
    assert_eq!(labels, ["FSR", "NIS", "Linear", "Nearest", "Pixel"]);
    let values: Vec<&str> = GamescopeFilter::ALL.iter().map(|f| f.value()).collect();
    assert_eq!(values, ["fsr", "nis", "linear", "nearest", "pixel"]);
}

#[test]
fn the_sharpness_is_disabled_off_fsr_or_with_the_body() {
    let available = CapabilityGate::default();
    let unavailable = CapabilityGate {
        unavailable: true,
        ..CapabilityGate::default()
    };
    let fsr = on().with_filter(Some(GamescopeFilter::Fsr));
    assert!(!fsr.sharpness_disabled(&available));
    assert!(fsr.sharpness_disabled(&unavailable));
    assert!(on().sharpness_disabled(&available));
    let off = GamescopeRecord {
        enabled: false,
        ..fsr
    };
    assert!(off.sharpness_disabled(&available));
}

#[test]
fn the_body_is_disabled_while_off_or_unavailable() {
    let available = CapabilityGate::default();
    let unavailable = CapabilityGate {
        unavailable: true,
        ..CapabilityGate::default()
    };
    assert!(!on().body_disabled(&available));
    assert!(on().body_disabled(&unavailable));
    assert!(GamescopeRecord::default().body_disabled(&available));
}

#[test]
fn the_session_warning_needs_the_session_and_the_config_on() {
    assert_eq!(on().session_warning(true), Some(SESSION_WARNING));
    assert_eq!(on().session_warning(false), None);
    assert_eq!(GamescopeRecord::default().session_warning(true), None);
    assert!(SESSION_WARNING.contains("\u{201c}Allow nested\u{201d}"));
}

#[test]
fn number_text_parses_digits_in_range_and_refuses_anything_else() {
    for field in GamescopeNumber::ALL {
        assert_eq!(field.parse(""), Ok(None), "{field:?}");
        assert_eq!(field.parse("  "), Ok(None), "{field:?}");
        assert_eq!(field.parse(" 12 "), Ok(Some(12)), "{field:?}");
        for bad in ["-5", "+5", "6.5", "60fps", "abc", "4294967296", "1 2"] {
            assert!(field.parse(bad).is_err(), "{field:?} {bad}");
        }
    }
    let width = GamescopeNumber::InternalWidth;
    assert_eq!(width.parse("0"), Err(WHOLE_NUMBER_INVALID));
    assert_eq!(width.parse("4294967295"), Ok(Some(u32::MAX)));
    assert_eq!(
        GamescopeNumber::FrameRateLimit.parse("0"),
        Err(WHOLE_NUMBER_INVALID)
    );
    let sharpness = GamescopeNumber::FsrSharpness;
    assert_eq!(sharpness.parse("0"), Ok(Some(0)));
    assert_eq!(sharpness.parse("20"), Ok(Some(20)));
    assert_eq!(sharpness.parse("21"), Err(SHARPNESS_INVALID));
    assert_eq!(sharpness.parse("x"), Err(SHARPNESS_INVALID));
    assert_eq!(width.placeholder(), "auto");
    assert_eq!(GamescopeNumber::FrameRateLimit.placeholder(), "unlimited");
    assert_eq!(sharpness.placeholder(), "0-20");
}

#[test]
fn every_number_field_sets_and_reads_its_own_slot() {
    for field in GamescopeNumber::ALL {
        let next = on().with_number(field, Some(9));
        assert_eq!(next.number(field), Some(9), "{field:?}");
        for other in GamescopeNumber::ALL.into_iter().filter(|o| *o != field) {
            assert_eq!(next.number(other), None, "{field:?} left {other:?}");
        }
        assert_eq!(next.text(GamescopeText::Number(field)), "9");
        assert_eq!(next.with_number(field, None), on());
    }
    let huge = on().with_number(GamescopeNumber::FsrSharpness, Some(999));
    assert_eq!(huge.fsr_sharpness, Some(u8::MAX));
}

#[test]
fn extra_args_split_on_single_spaces_and_join_back() {
    assert_eq!(parse_extra_args(""), Vec::<String>::new());
    assert_eq!(parse_extra_args("   "), Vec::<String>::new());
    assert_eq!(
        parse_extra_args(" --hdr-itm-enable  --expose-wayland "),
        ["--hdr-itm-enable", "--expose-wayland"]
    );
    // Classic splits on ' ' only: a tab stays inside an argument.
    assert_eq!(parse_extra_args("-a\t1 -b"), ["-a\t1", "-b"]);
    assert_eq!(
        extra_args_text(&["-a".to_owned(), "-b".to_owned()]),
        "-a -b"
    );
    assert_eq!(extra_args_text(&[]), "");
}

#[test]
fn text_edits_parse_or_refuse_and_apply_routes_every_edit() {
    let record = on();
    let text = GamescopeText::Number(GamescopeNumber::FrameRateLimit);
    assert_eq!(
        record.with_text(text, "90").map(|r| r.frame_rate_limit),
        Ok(Some(90))
    );
    assert_eq!(record.with_text(text, "9x"), Err(WHOLE_NUMBER_INVALID));
    let args = record
        .apply(&GamescopeEdit::Text(
            GamescopeText::ExtraArgs,
            "-a  -b".into(),
        ))
        .expect("args");
    assert_eq!(args.extra_args, ["-a", "-b"]);
    assert_eq!(args.text(GamescopeText::ExtraArgs), "-a -b");
    assert!(
        !record
            .apply(&GamescopeEdit::Enabled(false))
            .expect("off")
            .enabled
    );
    assert_eq!(
        record
            .apply(&GamescopeEdit::ResolutionPreset(
                ResolutionTarget::Internal,
                "1280x720".into()
            ))
            .map(|r| r.resolution(ResolutionTarget::Internal)),
        Ok((Some(1280), Some(720)))
    );
    assert_eq!(
        record
            .apply(&GamescopeEdit::Filter(Some(GamescopeFilter::Nis)))
            .map(|r| r.upscale_filter),
        Ok(Some(GamescopeFilter::Nis))
    );
    assert_eq!(
        record.apply(&GamescopeEdit::Flag(GamescopeFlag::Borderless, true)),
        Ok(record.with_flag(GamescopeFlag::Borderless, true))
    );
    assert_eq!(GamescopeText::ExtraArgs.id(), "extra_args");
    assert_eq!(
        GamescopeText::Number(GamescopeNumber::OutputHeight).id(),
        "output_height"
    );
}

#[test]
fn resolution_targets_name_their_fields_and_copy() {
    assert_eq!(
        ResolutionTarget::Internal.width(),
        GamescopeNumber::InternalWidth
    );
    assert_eq!(
        ResolutionTarget::Output.height(),
        GamescopeNumber::OutputHeight
    );
    assert_eq!(ResolutionTarget::Internal.help(), "Game renders at");
    assert_eq!(ResolutionTarget::Output.label(), "Output Resolution");
}

#[test]
fn only_the_enable_checkbox_takes_edits_while_the_body_is_disabled() {
    let available = CapabilityGate::default();
    let unavailable = CapabilityGate {
        unavailable: true,
        ..CapabilityGate::default()
    };
    let sharpness = GamescopeEdit::Text(
        GamescopeText::Number(GamescopeNumber::FsrSharpness),
        "5".into(),
    );
    let flag = GamescopeEdit::Flag(GamescopeFlag::Hdr, true);
    let enable = GamescopeEdit::Enabled(true);
    let off = GamescopeRecord::default();
    assert!(off.accepts(&enable, &available));
    assert!(!off.accepts(&flag, &available));
    assert!(on().accepts(&flag, &available));
    assert!(!on().accepts(&flag, &unavailable));
    assert!(on().accepts(&enable, &unavailable));
    // The sharpness takes edits only with the FSR filter.
    assert!(!on().accepts(&sharpness, &available));
    let fsr = on().with_filter(Some(GamescopeFilter::Fsr));
    assert!(fsr.accepts(&sharpness, &available));
    assert!(!fsr.accepts(&sharpness, &unavailable));
}

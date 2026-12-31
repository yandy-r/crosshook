use super::{LogFilter, RendererChoice, RendererInfo, RendererSource};

#[test]
fn log_filter_parse_round_trips_as_str() {
    for &filter in LogFilter::ALL {
        assert_eq!(LogFilter::parse(filter.as_str()), Some(filter));
        assert_eq!(
            LogFilter::parse(&format!("  {} \n", filter.as_str())),
            Some(filter)
        );
    }
    assert_eq!(LogFilter::parse(""), Some(LogFilter::Info));
    assert_eq!(LogFilter::parse("   "), Some(LogFilter::Info));
    for unknown in ["DEBUG", "Info", "crosshook=debug", "warn,crosshook=trace"] {
        assert_eq!(LogFilter::parse(unknown), None, "{unknown}");
    }
}

#[test]
fn active_renderer_text_names_the_reason_when_known() {
    let mut info = RendererInfo {
        persisted: RendererChoice::Auto,
        effective: RendererChoice::Lavapipe,
        requested: RendererChoice::Auto,
        source: RendererSource::Default,
        reason: String::new(),
    };
    assert_eq!(
        info.active_text(),
        "Software — lavapipe (CPU Vulkan) (from default)"
    );
    info.reason = "the previous renderer could not open a window".to_owned();
    assert_eq!(
        info.active_text(),
        "Software — lavapipe (CPU Vulkan) (from default), because the previous renderer could not open a window"
    );
    assert_eq!(
        RendererChoice::parse("software"),
        Some(RendererChoice::Lavapipe)
    );
}

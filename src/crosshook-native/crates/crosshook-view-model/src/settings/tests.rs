use super::LogFilter;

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

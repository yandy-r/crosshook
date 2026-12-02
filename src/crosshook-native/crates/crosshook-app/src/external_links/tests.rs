use super::*;

fn rejects(input: &str, expected: LinkError) {
    assert_eq!(validate(input), Err(expected), "input: {input:?}");
}

#[test]
fn allowed_hosts_and_subdomains_pass() {
    for input in [
        "https://protondb.com",
        "https://www.protondb.com/app/1245620",
        "https://www.protondb.com/app/1245620?sort=new#reports",
        "https://steamgriddb.com/",
        "https://www.steamgriddb.com/game/5250",
        "https://cdn2.steamgriddb.com/grid/abc.png",
        "HTTPS://WWW.ProtonDB.COM/app/1",
        "https://www.protondb.com:443/app/1",
    ] {
        assert!(validate(input).is_ok(), "input: {input:?}");
    }
}

#[test]
fn the_normalized_url_is_returned() {
    let url = validate("HTTPS://WWW.ProtonDB.COM:443/app/1").unwrap();
    assert_eq!(url.as_str(), "https://www.protondb.com/app/1");
    // A backslash is a path separator for https: the host stays the allowed one.
    let url = validate(r"https://www.protondb.com\@evil.example/").unwrap();
    assert_eq!(url.host_str(), Some("www.protondb.com"));
}

#[test]
fn empty_and_oversized_input_is_rejected() {
    rejects("", LinkError::Empty);
    let long = format!("https://www.protondb.com/{}", "a".repeat(MAX_LINK_LEN));
    rejects(&long, LinkError::TooLong);
}

#[test]
fn whitespace_and_control_characters_are_rejected() {
    for input in [
        " https://www.protondb.com/",
        "https://www.protondb.com/ ",
        "https://www.proton\tdb.com/",
        "https://www.protondb.com/\napp",
        "https://evil.example\r\n.protondb.com/",
        "https://www.protondb.com/\u{0}",
        "https://www.protondb.com/\u{2028}",
        "https://www.protondb.com/\u{a0}",
        "https://www.protondb.com/\u{200b}",
    ] {
        let result = validate(input);
        assert!(
            matches!(
                result,
                Err(LinkError::UnexpectedCharacters | LinkError::NonAscii)
            ),
            "input: {input:?} gave {result:?}"
        );
    }
}

#[test]
fn http_and_other_schemes_are_rejected() {
    for input in [
        "http://www.protondb.com/",
        "file:///etc/passwd",
        "file://protondb.com/etc/passwd",
        "javascript:alert(1)",
        "JavaScript:alert(document.domain)//https://www.protondb.com/",
        "data:text/html,<script>alert(1)</script>",
        "ftp://protondb.com/",
        "steam://run/1245620",
        "wss://www.protondb.com/",
    ] {
        rejects(input, LinkError::SchemeNotAllowed);
    }
}

#[test]
fn relative_and_malformed_input_is_rejected() {
    for input in [
        "www.protondb.com",
        "//www.protondb.com/",
        "/app/1",
        "https://",
        "https://[::1",
        "not a url",
    ] {
        assert!(validate(input).is_err(), "input: {input:?}");
    }
    rejects("www.protondb.com", LinkError::Malformed);
    rejects("https://", LinkError::Malformed);
}

#[test]
fn lookalike_hosts_are_rejected() {
    for input in [
        "https://protondb.com.evil.tld/",
        "https://www.protondb.com.evil.tld/app/1",
        "https://evilprotondb.com/",
        "https://notsteamgriddb.com/",
        "https://protondb.co/",
        "https://protondb.com.",
        "https://www.protondb.com./app/1",
        "https://steamgriddb.com.evil.tld/",
        "https://protondb-com.evil.tld/",
        "https://example.com/https://www.protondb.com/",
        "https://example.com/?u=https://www.protondb.com/",
        "https://example.com#.protondb.com",
    ] {
        rejects(input, LinkError::HostNotAllowed);
    }
}

#[test]
fn userinfo_tricks_are_rejected() {
    for input in [
        "https://www.protondb.com@evil.tld/",
        "https://user@www.protondb.com/",
        "https://user:pass@www.protondb.com/",
        "https://:pass@www.protondb.com/",
        "https://www.protondb.com%40evil.tld@evil.tld/",
    ] {
        let result = validate(input);
        assert!(
            matches!(
                result,
                Err(LinkError::CredentialsNotAllowed | LinkError::HostNotAllowed)
            ),
            "input: {input:?} gave {result:?}"
        );
    }
    rejects(
        "https://www.protondb.com@evil.tld/",
        LinkError::CredentialsNotAllowed,
    );
}

#[test]
fn idn_homographs_are_rejected() {
    for input in [
        // Cyrillic о and е, Greek ο, full-width letters.
        "https://www.pr\u{043e}tondb.com/",
        "https://steamgridd\u{0431}.com/",
        "https://protondb.c\u{03bf}m/",
        "https://\u{ff50}\u{ff52}\u{ff4f}tondb.com/",
        "https://xn--prtondb-0ng.com/",
        "https://www.xn--protondb-.com/",
    ] {
        let result = validate(input);
        assert!(
            matches!(
                result,
                Err(LinkError::HostNotAllowed | LinkError::NonAscii | LinkError::Malformed)
            ),
            "input: {input:?} gave {result:?}"
        );
    }
}

#[test]
fn ip_hosts_and_custom_ports_are_rejected() {
    rejects("https://127.0.0.1/", LinkError::HostNotAllowed);
    rejects("https://[::1]/", LinkError::HostNotAllowed);
    rejects("https://2130706433/", LinkError::HostNotAllowed);
    rejects("https://www.protondb.com:8443/", LinkError::PortNotAllowed);
    rejects("https://www.protondb.com:80/", LinkError::PortNotAllowed);
}

#[test]
fn error_messages_never_echo_the_link() {
    let secret = "https://user:hunter2@evil.tld/";
    let message = validate(secret).unwrap_err().to_string();
    assert!(!message.contains("hunter2") && !message.contains("evil.tld"));
}

#[test]
fn parser_quirks_end_on_an_allowed_host_or_are_rejected() {
    // Accepted forms are opened in their normalized spelling.
    for (input, normalized) in [
        (
            "https:www.protondb.com/app/1",
            "https://www.protondb.com/app/1",
        ),
        (
            r"https:\\www.protondb.com\app",
            "https://www.protondb.com/app",
        ),
        ("https://%70rotondb.com/", "https://protondb.com/"),
        (
            "https://www.protondb.com/a/../b/./c",
            "https://www.protondb.com/b/c",
        ),
    ] {
        assert_eq!(
            validate(input).map(|url| url.as_str().to_owned()),
            Ok(normalized.to_owned()),
            "input: {input:?}"
        );
    }
    for input in [
        "https://0x7f.0.0.1/",
        "https://0177.0.0.1/",
        "https://protondb%2ecom.evil.tld/",
        "https://protondb.com%2fevil.tld/",
        "https://a..protondb.com/",
        "https://..protondb.com/",
        "https://.protondb.com/",
    ] {
        assert!(validate(input).is_err(), "input: {input:?}");
    }
}

#[test]
fn the_readiness_documentation_hosts_pass() {
    for input in [
        "https://github.com/ValveSoftware/gamescope",
        "https://github.com/ValveSoftware/gamescope/issues",
        "https://github.com/Open-Wine-Components/umu-launcher",
        "https://wiki.cachyos.org/",
        "https://wiki.cachyos.org/configuration/gaming/",
        "https://wiki.winehq.org/",
        "https://wiki.winehq.org/Winetricks",
    ] {
        assert!(validate(input).is_ok(), "input: {input:?}");
    }
}

#[test]
fn the_readiness_documentation_hosts_match_exactly_without_subdomains() {
    for input in [
        "https://gist.github.com/someone/abc",
        "https://api.github.com/repos/ValveSoftware/gamescope",
        "https://www.github.com/ValveSoftware/gamescope",
        "https://docs.github.com/",
        "https://en.wiki.cachyos.org/",
        "https://www.wiki.cachyos.org/",
        "https://old.wiki.winehq.org/",
    ] {
        rejects(input, LinkError::HostNotAllowed);
    }
    // The three hosts are exact: a subdomain list entry is only for ProtonDB and SteamGridDB.
    for host in EXACT_HOSTS {
        assert!(validate(&format!("https://{host}/")).is_ok(), "{host}");
        assert!(
            !ALLOWED_HOSTS.contains(host),
            "{host} is not also a subdomain-matching host"
        );
    }
    for input in [
        "https://www.protondb.com/app/1",
        "https://cdn2.steamgriddb.com/grid/abc.png",
    ] {
        assert!(validate(input).is_ok(), "subdomains still pass: {input:?}");
    }
}

#[test]
fn lookalikes_of_the_readiness_documentation_hosts_are_rejected() {
    for input in [
        "https://github.com.evil.example/",
        "https://evilgithub.com/",
        "https://notgithub.com/ValveSoftware/gamescope",
        "https://github.co/",
        "https://github.io/",
        "https://raw.githubusercontent.com/ValveSoftware/gamescope/master/README.md",
        "https://wiki.cachyos.org.evil.example/",
        "https://cachyos.org/",
        "https://evilwiki.cachyos.org/",
        "https://wiki.winehq.org.evil.example/",
        "https://winehq.org/",
        "https://www.winehq.org/",
        "https://example.com/https://github.com/",
        "https://github.com.",
    ] {
        rejects(input, LinkError::HostNotAllowed);
    }
    rejects(
        "http://github.com/ValveSoftware/gamescope",
        LinkError::SchemeNotAllowed,
    );
    rejects("http://wiki.winehq.org/", LinkError::SchemeNotAllowed);
    rejects(
        "https://github.com@evil.example/",
        LinkError::CredentialsNotAllowed,
    );
    rejects(
        "https://user:pass@wiki.cachyos.org/",
        LinkError::CredentialsNotAllowed,
    );
    rejects("https://github.com:8443/", LinkError::PortNotAllowed);
}

#[test]
fn every_built_in_readiness_docs_url_can_be_opened() {
    use crosshook_core::onboarding::catalog::{
        parse_readiness_catalog_toml, DEFAULT_READINESS_CATALOG_TOML,
    };
    use crosshook_core::onboarding::{STEAM_DECK_CAVEATS_DOCS_URL, UMU_LAUNCHER_DOCS_URL};

    let (entries, warnings, _) =
        parse_readiness_catalog_toml(DEFAULT_READINESS_CATALOG_TOML, "built-in");
    assert!(
        warnings.is_empty(),
        "the built-in catalog parses: {warnings:?}"
    );
    assert!(!entries.is_empty(), "the built-in catalog lists tools");
    let urls = entries
        .iter()
        .map(|entry| (entry.tool_id.as_str(), entry.docs_url.as_str()))
        .chain([
            ("umu install guidance", UMU_LAUNCHER_DOCS_URL),
            ("steam deck caveats", STEAM_DECK_CAVEATS_DOCS_URL),
        ]);
    for (what, url) in urls {
        assert!(
            validate(url).is_ok(),
            "the docs link of {what} is refused: {url}"
        );
    }
}

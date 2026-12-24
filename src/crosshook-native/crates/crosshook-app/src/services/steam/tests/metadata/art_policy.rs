//! Settings → `ArtAccess`, and the injected download's contract per `KeyPolicy`:
//! the shared lookup keeps its keyless CDN chain, the editor's fetch is
//! cache-only when offline or keyless, unreadable settings fail closed, and
//! the key never reaches a trace or a `Debug` line.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crosshook_core::game_images::GameImageType;
use crosshook_core::metadata::MetadataStore;
use crosshook_core::settings::{AppSettingsData, SettingsStore};
use tokio_util::sync::CancellationToken;

use super::super::super::metadata::{fetch_art_with, ArtAccess, KeyPolicy};
use super::{counting_download, cover_row, FRESH, STALE};
use crate::services::trace_capture::TraceCapture;
use crate::AppErrorKind;

#[tokio::test]
async fn shared_lookup_keeps_the_keyless_cdn_chain_and_gates_only_offline() {
    let temp = tempfile::tempdir().unwrap();
    let settings = SettingsStore::with_base_path(temp.path().join("settings"));
    let policy = KeyPolicy::CdnWithoutKey;

    // No settings file: keyless, and the shared lookup still downloads (the
    // public Steam CDN chain) with no key.
    let seen_key = Arc::new(std::sync::Mutex::new(None));
    let calls = Arc::new(AtomicUsize::new(0));
    let captured = Arc::clone(&seen_key);
    let counting = Arc::clone(&calls);
    let result = fetch_art_with(
        MetadataStore::disabled(),
        settings.clone(),
        "220".into(),
        GameImageType::Cover,
        policy,
        CancellationToken::new(),
        move |_, _, _, key| {
            counting.fetch_add(1, Ordering::SeqCst);
            *captured.lock().unwrap() = key;
            std::future::ready(Ok(Some("cdn.png".into())))
        },
    )
    .await
    .unwrap();
    assert_eq!(result.as_deref(), Some("cdn.png"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(seen_key.lock().unwrap().is_none());

    // Keyed: the download runs (with the key) and its outcome is the contract.
    settings
        .save(&AppSettingsData {
            steamgriddb_api_key: Some("test-only-key".into()),
            ..Default::default()
        })
        .unwrap();
    for outcome in ["ok", "none", "failed"] {
        let captured = Arc::clone(&seen_key);
        let expected = match outcome {
            "ok" => Ok(Some("downloaded.png".into())),
            "none" => Err(AppErrorKind::Unavailable),
            _ => Err(AppErrorKind::Io),
        };
        let result = fetch_art_with(
            MetadataStore::disabled(),
            settings.clone(),
            "220".into(),
            GameImageType::Cover,
            policy,
            CancellationToken::new(),
            move |_, _, _, key| {
                *captured.lock().unwrap() = key;
                std::future::ready(match outcome {
                    "ok" => Ok(Some("downloaded.png".into())),
                    "none" => Ok(None),
                    _ => Err("download failed".into()),
                })
            },
        )
        .await;
        match (expected, result) {
            (Ok(expected), Ok(got)) => assert_eq!(expected, got, "{outcome}"),
            (Err(kind), Err(error)) => assert_eq!(error.kind(), kind, "{outcome}"),
            (expected, got) => panic!("{outcome}: expected {expected:?}, got {got:?}"),
        }
        assert_eq!(
            seen_key.lock().unwrap().as_deref(),
            Some("test-only-key"),
            "{outcome}: the download receives the configured key"
        );
    }

    // Offline mode is the only thing that gates the shared lookup, with or
    // without a key: nothing downloads and a store without art is Unavailable.
    for (label, data) in [
        (
            "offline, no key",
            AppSettingsData {
                offline_mode: true,
                ..Default::default()
            },
        ),
        (
            "offline, keyed",
            AppSettingsData {
                offline_mode: true,
                steamgriddb_api_key: Some("test-only-key".into()),
                ..Default::default()
            },
        ),
    ] {
        settings.save(&data).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let result = fetch_art_with(
            MetadataStore::disabled(),
            settings.clone(),
            "220".into(),
            GameImageType::Cover,
            policy,
            CancellationToken::new(),
            counting_download(&calls),
        )
        .await
        .unwrap_err();
        assert_eq!(result.kind(), AppErrorKind::Unavailable, "{label}");
        assert_eq!(calls.load(Ordering::SeqCst), 0, "{label}: the download ran");
    }
}

#[tokio::test]
async fn profile_fetch_is_cache_only_when_offline_or_keyless() {
    let temp = tempfile::tempdir().unwrap();
    let settings = SettingsStore::with_base_path(temp.path().join("settings"));
    let policy = KeyPolicy::CacheOnlyWithoutKey;
    let sentinel = format!("test-only-{}", uuid::Uuid::new_v4());
    for (label, data) in [
        (
            "offline with a key",
            AppSettingsData {
                offline_mode: true,
                steamgriddb_api_key: Some(sentinel.clone()),
                ..Default::default()
            },
        ),
        ("no key", AppSettingsData::default()),
        (
            "blank key",
            AppSettingsData {
                steamgriddb_api_key: Some("   ".into()),
                ..Default::default()
            },
        ),
    ] {
        settings.save(&data).unwrap();
        for (state, expires_at, exists, row) in [
            ("fresh", FRESH, true, true),
            ("stale", STALE, true, true),
            ("missing file", FRESH, false, true),
            ("no row", FRESH, false, false),
        ] {
            let store = MetadataStore::open_in_memory().unwrap();
            let expected = row
                .then(|| {
                    cover_row(
                        &store,
                        temp.path(),
                        &format!("{label}-{state}.png"),
                        expires_at,
                        exists,
                    )
                })
                .flatten();
            let calls = Arc::new(AtomicUsize::new(0));
            let result = fetch_art_with(
                store,
                settings.clone(),
                "220".into(),
                GameImageType::Cover,
                policy,
                CancellationToken::new(),
                counting_download(&calls),
            )
            .await;
            assert_eq!(
                calls.load(Ordering::SeqCst),
                0,
                "{label}/{state}: the download ran"
            );
            match (expected, result) {
                (Some(path), Ok(Some(got))) => assert_eq!(path, got, "{label}/{state}"),
                (None, Err(error)) => {
                    assert_eq!(error.kind(), AppErrorKind::Unavailable, "{label}/{state}");
                }
                (expected, result) => {
                    panic!("{label}/{state}: expected {expected:?}, got {result:?}")
                }
            }
        }
    }

    // Keyed and online, the editor's fetch downloads with the key.
    settings
        .save(&AppSettingsData {
            steamgriddb_api_key: Some(sentinel.clone()),
            ..Default::default()
        })
        .unwrap();
    let seen_key = Arc::new(std::sync::Mutex::new(None));
    let captured = Arc::clone(&seen_key);
    let result = fetch_art_with(
        MetadataStore::disabled(),
        settings.clone(),
        "220".into(),
        GameImageType::Cover,
        policy,
        CancellationToken::new(),
        move |_, _, _, key| {
            *captured.lock().unwrap() = key;
            std::future::ready(Ok(Some("steamgriddb.png".into())))
        },
    )
    .await
    .unwrap();
    assert_eq!(result.as_deref(), Some("steamgriddb.png"));
    assert_eq!(seen_key.lock().unwrap().as_deref(), Some(sentinel.as_str()));

    // Cache-only again (keyless): an invalid app id is refused by core's
    // guard before the cache is read, with core's message.
    settings.save(&AppSettingsData::default()).unwrap();
    let error = fetch_art_with(
        MetadataStore::open_in_memory().unwrap(),
        settings,
        "../bad".into(),
        GameImageType::Cover,
        policy,
        CancellationToken::new(),
        counting_download(&Arc::new(AtomicUsize::new(0))),
    )
    .await
    .unwrap_err();
    assert!(
        error.message().contains("invalid app_id"),
        "{}",
        error.message()
    );
}

#[tokio::test]
async fn api_key_never_reaches_traces_and_unreadable_settings_are_cache_only() {
    let temp = tempfile::tempdir().unwrap();
    let settings = SettingsStore::with_base_path(temp.path().join("settings"));
    let sentinel = format!("test-only-{}", uuid::Uuid::new_v4());
    settings
        .save(&AppSettingsData {
            steamgriddb_api_key: Some(sentinel.clone()),
            ..Default::default()
        })
        .unwrap();
    let capture = TraceCapture::default();
    let _guard = tracing::subscriber::set_default(capture.clone());
    for outcome in ["success", "auth", "network"] {
        let expected = sentinel.clone();
        let dispatch = tracing::Dispatch::new(capture.clone());
        let result = fetch_art_with(
            MetadataStore::disabled(),
            settings.clone(),
            "220".into(),
            GameImageType::Cover,
            KeyPolicy::CdnWithoutKey,
            CancellationToken::new(),
            move |_, _, _, key| async move {
                assert_eq!(key.as_deref(), Some(expected.as_str()));
                tracing::dispatcher::with_default(&dispatch, || {
                    tracing::info!(outcome, "image fetch outcome");
                });
                if outcome == "success" {
                    Ok(Some("image.png".into()))
                } else {
                    Ok(None)
                }
            },
        )
        .await;
        assert_eq!(result.is_ok(), outcome == "success");
    }

    // Offline with the same key present: nothing downloads and the key is
    // never handed anywhere, so it cannot reach a trace either.
    settings
        .save(&AppSettingsData {
            offline_mode: true,
            steamgriddb_api_key: Some(sentinel.clone()),
            ..Default::default()
        })
        .unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let result = fetch_art_with(
        MetadataStore::open_in_memory().unwrap(),
        settings.clone(),
        "220".into(),
        GameImageType::Cover,
        KeyPolicy::CdnWithoutKey,
        CancellationToken::new(),
        counting_download(&calls),
    )
    .await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(result.unwrap_err().kind(), AppErrorKind::Unavailable);

    // Malformed settings fail closed for both policies: the offline state is
    // unknown, so no lookup may reach the network.
    std::fs::write(settings.base_path.join("settings.toml"), "invalid = [").unwrap();
    for policy in [KeyPolicy::CdnWithoutKey, KeyPolicy::CacheOnlyWithoutKey] {
        let calls = Arc::new(AtomicUsize::new(0));
        let result = fetch_art_with(
            MetadataStore::disabled(),
            settings.clone(),
            "220".into(),
            GameImageType::Cover,
            policy,
            CancellationToken::new(),
            counting_download(&calls),
        )
        .await
        .unwrap_err();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "{policy:?}: the download ran"
        );
        assert_eq!(result.kind(), AppErrorKind::Unavailable, "{policy:?}");
        assert_eq!(
            ArtAccess::from_settings(&settings, policy),
            ArtAccess::CacheOnly,
            "{policy:?}"
        );
    }
    {
        let output = capture.0.lock().unwrap();
        assert!(output.contains("image fetch outcome"));
        // The classification ran on this thread, so the capture saw its log
        // line: the malformed file is reported by its redacted summary only.
        assert!(output.contains("settings unreadable; game art is cache-only"));
        assert!(!output.contains("invalid = ["));
        assert!(!output.contains(&sentinel));
    }
}

#[test]
fn art_access_gates_offline_for_every_policy_and_fails_closed_when_unreadable() {
    let temp = tempfile::tempdir().unwrap();
    let settings = SettingsStore::with_base_path(temp.path().join("settings"));
    let key = format!("test-only-{}", uuid::Uuid::new_v4());
    let policies = [KeyPolicy::CdnWithoutKey, KeyPolicy::CacheOnlyWithoutKey];

    // No file yet: valid, online and keyless. Only the shared lookup may
    // download (the public Steam CDN); the editor's fetch is cache-only.
    assert_eq!(
        ArtAccess::from_settings(&settings, KeyPolicy::CdnWithoutKey),
        ArtAccess::Online(None)
    );
    assert_eq!(
        ArtAccess::from_settings(&settings, KeyPolicy::CacheOnlyWithoutKey),
        ArtAccess::CacheOnly
    );

    // Keyed and online: both policies download with the key.
    settings
        .save(&AppSettingsData {
            steamgriddb_api_key: Some(key.clone()),
            ..Default::default()
        })
        .unwrap();
    for policy in policies {
        assert_eq!(
            ArtAccess::from_settings(&settings, policy),
            ArtAccess::Online(Some(key.clone())),
            "{policy:?}"
        );
    }
    let debug = format!("{:?}", ArtAccess::from_settings(&settings, policies[0]));
    assert!(debug.contains("<redacted>"));
    assert!(!debug.contains(&key));

    // Offline with a key: cache-only for both policies.
    settings
        .save(&AppSettingsData {
            offline_mode: true,
            steamgriddb_api_key: Some(key.clone()),
            ..Default::default()
        })
        .unwrap();
    for policy in policies {
        assert_eq!(
            ArtAccess::from_settings(&settings, policy),
            ArtAccess::CacheOnly,
            "{policy:?}"
        );
    }

    // A blank key is no key.
    settings
        .save(&AppSettingsData {
            steamgriddb_api_key: Some("  ".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        ArtAccess::from_settings(&settings, KeyPolicy::CdnWithoutKey),
        ArtAccess::Online(None)
    );
    assert_eq!(
        ArtAccess::from_settings(&settings, KeyPolicy::CacheOnlyWithoutKey),
        ArtAccess::CacheOnly
    );

    // Malformed TOML: the offline state is unknown, so cache-only for both.
    std::fs::write(
        settings.base_path.join("settings.toml"),
        "steamgriddb_api_key = [",
    )
    .unwrap();
    for policy in policies {
        assert_eq!(
            ArtAccess::from_settings(&settings, policy),
            ArtAccess::CacheOnly,
            "{policy:?}"
        );
    }

    // An unreadable settings directory fails closed the same way.
    let blocked = temp.path().join("settings-blocked");
    std::fs::write(&blocked, b"not a directory").unwrap();
    for policy in policies {
        assert_eq!(
            ArtAccess::from_settings(&SettingsStore::with_base_path(blocked.clone()), policy),
            ArtAccess::CacheOnly,
            "{policy:?}"
        );
    }
}

use std::time::Duration;

use sha2::{Digest, Sha512};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::super::{hex_encode, install_version_with_progress, InstallError};
use super::support::{make_version, minimal_ge_proton_tar_gz};
use crate::protonup::ProtonUpInstallRequest;

#[tokio::test]
async fn cancellation_interrupts_a_stalled_archive_response() {
    let server = MockServer::start().await;
    let requested = std::sync::Arc::new(Notify::new());
    let notify = requested.clone();
    Mock::given(method("GET"))
        .and(path("/archive.tar.gz"))
        .respond_with(move |_: &Request| {
            notify.notify_one();
            ResponseTemplate::new(200).set_delay(Duration::from_secs(10))
        })
        .mount(&server)
        .await;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("compatibilitytools.d");
    let request = ProtonUpInstallRequest {
        provider: "ge-proton".into(),
        version: "GE-Proton9-21".into(),
        target_root: root.to_string_lossy().into_owned(),
        force: false,
    };
    let version = make_version(
        &request.version,
        Some(&format!("{}/archive.tar.gz", server.uri())),
        None,
    );
    let token = CancellationToken::new();
    let install = install_version_with_progress(&request, &version, None, Some(token.clone()));
    let (result, ()) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(install, async {
            requested.notified().await;
            token.cancel();
        })
    })
    .await
    .expect("install did not stop after cancellation");
    assert!(matches!(result, Err(InstallError::Cancelled)), "{result:?}");
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
}

#[tokio::test]
async fn incomplete_forced_install_preserves_the_existing_build() {
    let version_name = "GE-Proton9-21";
    // A well-formed archive that passes the peek but has no Proton executable.
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let mut tar = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o644);
    header.set_size(0);
    tar.append_data(
        &mut header,
        format!("{version_name}/README"),
        std::io::empty(),
    )
    .unwrap();
    let archive = tar.into_inner().unwrap().finish().unwrap();
    let server = MockServer::start().await;
    mount_release(&server, archive).await;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("compatibilitytools.d");
    let prior = root.join(version_name);
    std::fs::create_dir_all(&prior).unwrap();
    std::fs::write(prior.join("proton"), b"existing build").unwrap();

    let request = ProtonUpInstallRequest {
        provider: "ge-proton".into(),
        version: version_name.into(),
        target_root: root.to_string_lossy().into_owned(),
        force: true,
    };
    let version = make_version(
        version_name,
        Some(&format!("{}/archive.tar.gz", server.uri())),
        Some(&format!("{}/archive.tar.gz.sha512sum", server.uri())),
    );
    let result = install_version_with_progress(&request, &version, None, None).await;
    assert!(result.is_err(), "{result:?}");
    assert_eq!(
        std::fs::read(prior.join("proton")).unwrap(),
        b"existing build"
    );
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);

    server.reset().await;
    mount_release(&server, minimal_ge_proton_tar_gz(version_name)).await;
    let result = install_version_with_progress(&request, &version, None, None)
        .await
        .unwrap();
    assert!(result.success);
    assert!(std::fs::read(prior.join("proton")).unwrap().is_empty());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);

    // A symlink used as a manual install can also be replaced. Its target
    // stays intact when the staging directory is cleaned up.
    let external = temp.path().join("external-build");
    std::fs::create_dir(&external).unwrap();
    std::fs::write(external.join("proton"), b"external build").unwrap();
    std::fs::remove_dir_all(&prior).unwrap();
    std::os::unix::fs::symlink(&external, &prior).unwrap();
    let result = install_version_with_progress(&request, &version, None, None)
        .await
        .unwrap();
    assert!(result.success);
    assert!(prior.symlink_metadata().unwrap().is_dir());
    assert_eq!(
        std::fs::read(external.join("proton")).unwrap(),
        b"external build"
    );
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 1);
}

async fn mount_release(server: &MockServer, archive: Vec<u8>) {
    let digest = hex_encode(&Sha512::digest(&archive));
    Mock::given(method("GET"))
        .and(path("/archive.tar.gz"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(archive))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/archive.tar.gz.sha512sum"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(format!("{digest}  archive.tar.gz")),
        )
        .mount(server)
        .await;
}

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::protonup::install_root::{pick_default_install_root, resolve_install_root_candidates};
use crate::protonup::progress::{Phase, ProgressEmitter};
use crate::protonup::providers::{self, ChecksumKind};
use crate::protonup::{ProtonUpAvailableVersion, ProtonUpInstallRequest, ProtonUpInstallResult};

use super::archive::{extract_archive, peek_archive};
use super::cancel::{check_cancelled, until_cancelled};
use super::download::{
    download_to_file, fetch_sha256_manifest, fetch_sha512_sidecar, hex_encode, release_client,
};
use super::errors::{map_io_err, InstallError};
use super::publish::publish_install;
use super::validation::{
    validate_archive_filename, validate_install_destination, validate_release_url,
};

/// Full-featured install orchestrator with progress events and cancellation.
///
/// Steps:
/// 1. Resolve provider and validate `supports_install`.
/// 2. Resolve `target_root` (default via install-root resolver if empty).
/// 3. Validate install destination.
/// 4. Download archive with per-chunk progress and cancellation checks.
/// 5. Verify checksum (dispatch by provider's `ChecksumKind`).
/// 6. Check the archive layout and extract into a private staging directory.
/// 7. Verify the Proton executable and publish the complete directory.
pub async fn install_version_with_progress(
    request: &ProtonUpInstallRequest,
    version_info: &ProtonUpAvailableVersion,
    emitter: Option<ProgressEmitter>,
    cancel: Option<CancellationToken>,
) -> Result<ProtonUpInstallResult, InstallError> {
    let emitter = emitter.as_ref();
    emit(emitter, Phase::Resolving, None);
    match install(request, version_info, emitter, cancel.as_ref()).await {
        Ok(result) => {
            emit(emitter, Phase::Done, None);
            Ok(result)
        }
        Err(StepError {
            error,
            progress_message,
        }) => {
            match &error {
                InstallError::Cancelled => emit(emitter, Phase::Cancelled, None),
                InstallError::AlreadyInstalled { .. } => {}
                _ => emit(
                    emitter,
                    Phase::Failed,
                    Some(progress_message.unwrap_or_else(|| error.to_string())),
                ),
            }
            Err(error)
        }
    }
}

async fn install(
    request: &ProtonUpInstallRequest,
    version_info: &ProtonUpAvailableVersion,
    emitter: Option<&ProgressEmitter>,
    cancel: Option<&CancellationToken>,
) -> Result<ProtonUpInstallResult, StepError> {
    check_cancelled(cancel)?;
    let checksum_kind = resolve_checksum_kind(request, version_info)?;
    let effective_root = resolve_target_root(request)?;
    let dest_dir = validate_install_destination(&effective_root)?;
    let download_url =
        version_info
            .download_url
            .as_deref()
            .ok_or_else(|| InstallError::DependencyMissing {
                reason: format!(
                    "no download URL available for version {}",
                    version_info.version
                ),
            })?;
    validate_release_url(download_url)?;
    let archive_filename = download_url
        .rsplit('/')
        .next()
        .unwrap_or("proton-archive.tar.gz");
    validate_archive_filename(archive_filename)?;
    let client = release_client()?;

    // Staging under the install root keeps publication on the same filesystem.
    // Discovery only sees the outer directory, which contains no Proton binary.
    let staging = Arc::new(
        tempfile::Builder::new()
            .prefix(".crosshook-proton-")
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in(&dest_dir)
            .map_err(|error| map_io_err(error, "failed to create Proton staging directory"))?,
    );
    let archive_path = staging.path().join(format!(".tmp.{archive_filename}"));
    let (sha512_digest, sha256_digest) = download_to_file(
        &client,
        download_url,
        &archive_path,
        emitter,
        cancel,
        version_info.asset_size,
    )
    .await?;

    check_cancelled(cancel)?;
    emit(emitter, Phase::Verifying, None);
    until_cancelled(
        cancel,
        verify_checksum(
            checksum_kind,
            &client,
            version_info,
            archive_filename,
            emitter,
            &sha512_digest,
            &sha256_digest,
        ),
    )
    .await?;

    let top_level_dir = peek_archive(archive_path.clone(), cancel.cloned()).await?;
    validate_archive_top_level(version_info, &top_level_dir)
        .map_err(|(error, message)| StepError::with_progress_message(error, message))?;
    let installed_dir = dest_dir.join(&top_level_dir);
    if !request.force && installed_dir.symlink_metadata().is_ok() {
        return Err(InstallError::AlreadyInstalled {
            path: installed_dir,
        }
        .into());
    }

    check_cancelled(cancel)?;
    let payload = staging.path().join("payload");
    std::fs::create_dir(&payload)
        .map_err(|error| map_io_err(error, "failed to create Proton extraction directory"))?;
    emit(emitter, Phase::Extracting, None);
    let extracted_top = extract_archive(
        archive_path,
        payload.clone(),
        Arc::clone(&staging),
        cancel.cloned(),
    )
    .await?;

    if extracted_top != top_level_dir {
        return Err(InstallError::Unknown(format!(
            "archive top-level directory changed between peek and extract (peek: {top_level_dir}, extract: {extracted_top})"
        )).into());
    }

    emit(emitter, Phase::Finalizing, None);
    let staged_dir = payload.join(top_level_dir);
    validate_proton_binary(&staged_dir)?;
    check_cancelled(cancel)?;
    // Publication is the commit point. A later cancellation cannot undo it.
    publish_install(&staged_dir, &installed_dir, request.force)?;

    tracing::info!(
        version = %version_info.version,
        path = %installed_dir.display(),
        "Proton version installed successfully"
    );
    Ok(ProtonUpInstallResult {
        success: true,
        installed_path: Some(installed_dir.to_string_lossy().to_string()),
        error_kind: None,
        error_message: None,
    })
}

fn emit(emitter: Option<&ProgressEmitter>, phase: Phase, message: Option<String>) {
    if let Some(emitter) = emitter {
        emitter.emit(phase, 0, None, message);
    }
}

fn resolve_checksum_kind(
    request: &ProtonUpInstallRequest,
    version_info: &ProtonUpAvailableVersion,
) -> Result<ChecksumKind, InstallError> {
    let registry = providers::registry();
    let provider = registry
        .iter()
        .find(|provider| provider.id() == request.provider.as_str());

    if let Some(provider) = provider {
        if !provider.supports_install() {
            return Err(InstallError::DependencyMissing {
                reason: "catalog-only provider".into(),
            });
        }
        return Ok(provider.checksum_kind());
    }

    Ok(match version_info.checksum_kind.as_deref() {
        Some("sha512") | Some("sha512-sidecar") => ChecksumKind::Sha512Sidecar,
        Some("sha256") | Some("sha256-manifest") => ChecksumKind::Sha256Manifest,
        _ => ChecksumKind::None,
    })
}

fn resolve_target_root(request: &ProtonUpInstallRequest) -> Result<String, InstallError> {
    if !request.target_root.trim().is_empty() {
        return Ok(request.target_root.clone());
    }

    let steam_path = None::<&Path>;
    let candidates = resolve_install_root_candidates(steam_path);
    match pick_default_install_root(&candidates) {
        Some(candidate) if candidate.writable => Ok(candidate.path.to_string_lossy().to_string()),
        _ => Err(InstallError::NoWritableInstallRoot),
    }
}

struct StepError {
    error: InstallError,
    progress_message: Option<String>,
}

impl From<InstallError> for StepError {
    fn from(error: InstallError) -> Self {
        Self {
            error,
            progress_message: None,
        }
    }
}

impl StepError {
    fn with_progress_message(error: InstallError, progress_message: String) -> Self {
        Self {
            error,
            progress_message: Some(progress_message),
        }
    }
}

async fn verify_checksum(
    checksum_kind: ChecksumKind,
    client: &reqwest::Client,
    version_info: &ProtonUpAvailableVersion,
    archive_filename: &str,
    emitter: Option<&ProgressEmitter>,
    sha512_digest: &[u8],
    sha256_digest: &[u8],
) -> Result<(), StepError> {
    match checksum_kind {
        ChecksumKind::Sha512Sidecar => {
            let checksum_url =
                version_info
                    .checksum_url
                    .as_deref()
                    .ok_or_else(|| {
                        let message = format!(
                            "provider requires SHA-512 sidecar checksum but no checksum URL is available for version {}",
                            version_info.version
                        );
                        StepError::with_progress_message(
                            InstallError::ChecksumMissing(message.clone()),
                            message,
                        )
                    })?;

            validate_release_url(checksum_url).map_err(StepError::from)?;
            let expected_hex = fetch_sha512_sidecar(client, checksum_url)
                .await
                .map_err(StepError::from)?;
            let actual_hex = hex_encode(sha512_digest);
            if actual_hex != expected_hex {
                let message = format!(
                    "SHA-512 checksum mismatch for {}: expected {expected_hex}, got {actual_hex}",
                    version_info.version
                );
                return Err(StepError::with_progress_message(
                    InstallError::ChecksumFailed(message.clone()),
                    message,
                ));
            }

            tracing::info!(version = %version_info.version, "SHA-512 checksum verified");
            Ok(())
        }
        ChecksumKind::Sha256Manifest => {
            let manifest_url = version_info
                .checksum_url
                .as_deref()
                .ok_or_else(|| {
                    InstallError::ChecksumMissing(format!(
                    "provider requires SHA256SUMS manifest but none is available for version {}",
                    version_info.version
                ))
                })
                .map_err(StepError::from)?;

            validate_release_url(manifest_url).map_err(StepError::from)?;
            let expected_hex = fetch_sha256_manifest(client, manifest_url, archive_filename)
                .await
                .map_err(StepError::from)?;
            let actual_hex = hex_encode(sha256_digest);
            if actual_hex != expected_hex {
                let message = format!(
                    "SHA-256 checksum mismatch for {}: expected {expected_hex}, got {actual_hex}",
                    version_info.version
                );
                return Err(StepError::with_progress_message(
                    InstallError::ChecksumFailed(message.clone()),
                    message,
                ));
            }

            tracing::info!(version = %version_info.version, "SHA-256 checksum verified");
            Ok(())
        }
        ChecksumKind::None => {
            tracing::warn!(
                version = %version_info.version,
                "provider does not publish checksums; skipping verification"
            );
            emit(
                emitter,
                Phase::Verifying,
                Some("provider does not publish checksums; skipping verification".into()),
            );
            Ok(())
        }
    }
}

fn validate_archive_top_level(
    version_info: &ProtonUpAvailableVersion,
    top_level_dir: &str,
) -> Result<(), (InstallError, String)> {
    // GE-Proton 11-5+ archives unpack to `<version>-x86_64`; older ones to `<version>`.
    let x86_64_dir = format!("{}-x86_64", version_info.version);
    if version_info.provider == "ge-proton"
        && top_level_dir != version_info.version
        && top_level_dir != x86_64_dir
    {
        let message = format!(
            "archive top-level directory '{top_level_dir}' does not match expected version '{}'",
            version_info.version
        );
        return Err((InstallError::InvalidPath(message.clone()), message));
    }

    Ok(())
}

fn validate_proton_binary(installed_dir: &Path) -> Result<(), InstallError> {
    let proton_bin = installed_dir.join("proton");
    if !proton_bin.is_file() {
        return Err(InstallError::Unknown(format!(
            "extracted archive does not contain a 'proton' executable at {}",
            proton_bin.display()
        )));
    }

    Ok(())
}

#[cfg(test)]
mod top_level_tests {
    use super::validate_archive_top_level;
    use crate::protonup::ProtonUpAvailableVersion;

    fn ge(version: &str) -> ProtonUpAvailableVersion {
        ProtonUpAvailableVersion {
            provider: "ge-proton".to_string(),
            version: version.to_string(),
            release_url: None,
            download_url: None,
            checksum_url: None,
            checksum_kind: None,
            asset_size: None,
            published_at: None,
        }
    }

    #[test]
    fn accepts_plain_and_x86_64_ge_proton_dirs() {
        assert!(validate_archive_top_level(&ge("GE-Proton9-21"), "GE-Proton9-21").is_ok());
        assert!(validate_archive_top_level(&ge("GE-Proton11-5"), "GE-Proton11-5-x86_64").is_ok());
    }

    #[test]
    fn rejects_arm_and_foreign_ge_proton_dirs() {
        assert!(validate_archive_top_level(&ge("GE-Proton11-5"), "GE-Proton11-5-aarch64").is_err());
        assert!(validate_archive_top_level(&ge("GE-Proton11-5"), "GE-Proton11-4-x86_64").is_err());
        assert!(validate_archive_top_level(&ge("GE-Proton11-5"), "x86_64").is_err());
    }
}

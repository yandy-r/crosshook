//! Runtime-only lists of the Settings page: the Proton provider catalog,
//! the trusted install roots and winetricks/protontricks detection
//! (Classic `protonup_list_providers`, `protonup_resolve_install_roots`
//! and `detect_protontricks_binary`). Each call fails on its own: a
//! failed call becomes `None` and the view falls back like Classic.

use crosshook_core::prefix_deps::BinaryDetectionResult;
use crosshook_core::protonup::install_root::InstallRootCandidate;
use crosshook_core::protonup::providers::ProtonUpProviderDescriptor;
use crosshook_view_model::settings::live_lists::{
    LiveData, ProviderEntry, RootEntry, ToolDetection,
};

use super::super::runtime;
use super::super::Session;

/// Fetches the three lists concurrently. Runs on tokio.
pub(super) async fn load_live_data(session: Session) -> LiveData {
    runtime::assert_off_ui_thread();
    let services = session.app().services();
    let providers = services.protonup.list_providers();
    let (roots, detection) = futures_util::join!(
        services.protonup.resolve_install_roots(None),
        services.prefix_deps.detect_binary(),
    );
    LiveData {
        providers: Some(providers.into_iter().map(provider_entry).collect()),
        roots: roots
            .ok()
            .map(|roots| roots.into_iter().map(root_entry).collect()),
        protontricks: detection.ok().map(tool_detection),
    }
}

fn provider_entry(descriptor: ProtonUpProviderDescriptor) -> ProviderEntry {
    ProviderEntry {
        id: descriptor.id,
        display_name: descriptor.display_name,
        supports_install: descriptor.supports_install,
    }
}

fn root_entry(candidate: InstallRootCandidate) -> RootEntry {
    RootEntry {
        path: candidate.path.to_string_lossy().into_owned(),
        writable: candidate.writable,
    }
}

pub(super) fn tool_detection(result: BinaryDetectionResult) -> ToolDetection {
    if result.found {
        ToolDetection::Found {
            binary_name: result.binary_name,
            source: result.source,
        }
    } else {
        ToolDetection::NotFound
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_maps_found_and_not_found() {
        let found = BinaryDetectionResult {
            found: true,
            binary_path: Some("/usr/bin/protontricks".into()),
            binary_name: "protontricks".into(),
            tool_type: None,
            source: "path".into(),
        };
        assert_eq!(
            tool_detection(found.clone()),
            ToolDetection::Found {
                binary_name: "protontricks".into(),
                source: "path".into(),
            }
        );
        assert_eq!(
            tool_detection(BinaryDetectionResult {
                found: false,
                ..found
            }),
            ToolDetection::NotFound
        );
    }
}

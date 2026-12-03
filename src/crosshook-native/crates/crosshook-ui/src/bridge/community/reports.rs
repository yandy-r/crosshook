//! The Compatibility page's Trainer reports: the manifests of the subscribed tap workspaces, the
//! list Classic reads with `community_list_profiles`.

use crosshook_core::community::{CommunityProfileIndexEntry, CompatibilityRating};
use crosshook_view_model::compatibility::{Rating, Report};
use crosshook_view_model::ServiceError;

use super::{run_on, AppCommunity, LocalFuture};

/// Report access used by the Compatibility page.
pub trait ReportsPort: 'static {
    /// Read the reports of the subscribed taps' local checkouts (no network).
    fn reports(&self) -> LocalFuture<Result<Vec<Report>, ServiceError>>;
}

impl ReportsPort for AppCommunity {
    fn reports(&self) -> LocalFuture<Result<Vec<Report>, ServiceError>> {
        let app = self.0.clone();
        let work = run_on(&self.0, async move {
            let index = app.services().community.list_profiles().await?;
            Ok::<_, ServiceError>(index.entries.into_iter().map(report).collect())
        });
        Box::pin(async move { work.await? })
    }
}

fn report(entry: CommunityProfileIndexEntry) -> Report {
    let metadata = entry.manifest.metadata;
    let relative_path = entry.relative_path.to_string_lossy().into_owned();
    Report {
        id: format!("{}::{relative_path}", entry.tap_url),
        tap_url: entry.tap_url,
        relative_path,
        game: metadata.game_name,
        trainer: metadata.trainer_name,
        trainer_version: non_empty(metadata.trainer_version),
        rating: match metadata.compatibility_rating {
            CompatibilityRating::Unknown => Rating::Unknown,
            CompatibilityRating::Broken => Rating::Broken,
            CompatibilityRating::Partial => Rating::Partial,
            CompatibilityRating::Working => Rating::Working,
            CompatibilityRating::Platinum => Rating::Platinum,
        },
        platform_tags: metadata.platform_tags,
        game_version: non_empty(metadata.game_version),
        proton_version: non_empty(metadata.proton_version),
        author: non_empty(metadata.author),
        description: non_empty(metadata.description),
    }
}

/// Classic skips a field whose text is empty.
fn non_empty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::fs;
    use std::task::{Context, Poll, Waker};
    use std::time::{Duration, Instant};

    use crosshook_core::community::{
        CommunityProfileManifest, CommunityProfileMetadata, CommunityTapSubscription,
        COMMUNITY_PROFILE_SCHEMA_VERSION,
    };
    use crosshook_core::profile::GameProfile;

    use super::*;
    use crate::testing;

    /// Polls a port future while the fixture app's runtime does the work.
    #[allow(clippy::disallowed_methods)] // test driver waits for the app runtime, never a UI thread
    fn wait<T>(future: LocalFuture<T>) -> T {
        let mut future = future;
        let mut cx = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Poll::Ready(value) = std::future::Future::poll(future.as_mut(), &mut cx) {
                return value;
            }
            assert!(Instant::now() < deadline, "port future did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[allow(clippy::disallowed_methods)] // test setup seeds a tap workspace, never on a UI thread
    fn write_manifest(path: &std::path::Path, metadata: CommunityProfileMetadata) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut value = serde_json::to_value(CommunityProfileManifest::new(
            metadata,
            GameProfile::default(),
        ))
        .unwrap();
        value.as_object_mut().unwrap().insert(
            "schema_version".to_owned(),
            serde_json::Value::from(COMMUNITY_PROFILE_SCHEMA_VERSION),
        );
        fs::write(path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    }

    #[test]
    fn the_production_port_lists_the_subscribed_workspaces_manifests() {
        let fixture = testing::fixture_app().expect("fixture app");
        let session = testing::fixture_session(&fixture);
        let port = AppCommunity::new(&session);
        assert_eq!(wait(port.reports()).expect("no taps"), Vec::<Report>::new());

        let tap = CommunityTapSubscription {
            url: "https://example.invalid/reports.git".to_owned(),
            ..CommunityTapSubscription::default()
        };
        let stores = fixture.app().stores();
        stores
            .settings
            .update(|settings| {
                settings.community_taps = vec![tap.clone()];
                Ok::<_, ()>(())
            })
            .unwrap()
            .unwrap();
        let workspace = stores.community_taps.resolve_workspace(&tap).unwrap();
        write_manifest(
            &workspace
                .local_path
                .join("profiles/hades/community-profile.json"),
            CommunityProfileMetadata {
                game_name: "Hades".to_owned(),
                game_version: "1.38".to_owned(),
                trainer_name: "FLiNG".to_owned(),
                trainer_version: "2.0".to_owned(),
                proton_version: String::new(),
                platform_tags: vec!["linux".to_owned(), "steam-deck".to_owned()],
                compatibility_rating: CompatibilityRating::Platinum,
                author: String::new(),
                description: "Runs well".to_owned(),
                trainer_sha256: None,
            },
        );

        let reports = wait(port.reports()).expect("one report");
        assert_eq!(
            reports,
            [Report {
                id: "https://example.invalid/reports.git::profiles/hades/community-profile.json"
                    .to_owned(),
                tap_url: "https://example.invalid/reports.git".to_owned(),
                relative_path: "profiles/hades/community-profile.json".to_owned(),
                game: "Hades".to_owned(),
                trainer: "FLiNG".to_owned(),
                trainer_version: Some("2.0".to_owned()),
                rating: Rating::Platinum,
                platform_tags: vec!["linux".to_owned(), "steam-deck".to_owned()],
                game_version: Some("1.38".to_owned()),
                proton_version: None,
                author: None,
                description: Some("Runs well".to_owned()),
            }]
        );
    }

    /// A page over a port that counts its reads, with the fixture's app events.
    #[gpui::test]
    fn a_lagged_app_bus_reads_the_reports_again(cx: &mut gpui::TestAppContext) {
        use std::cell::Cell;
        use std::rc::Rc;

        use gpui::{div, AppContext as _, Context, Entity, IntoElement, Render, Window};

        use crate::screens::compatibility::{CompatibilityHost, CompatibilityScreen};

        struct Counting(Rc<Cell<u32>>);

        impl ReportsPort for Counting {
            fn reports(&self) -> LocalFuture<Result<Vec<Report>, ServiceError>> {
                self.0.set(self.0.get() + 1);
                Box::pin(std::future::ready(Ok(Vec::new())))
            }
        }

        /// A root that only keeps the page alive.
        struct Root {
            _page: Entity<CompatibilityScreen>,
        }

        impl Render for Root {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
            }
        }

        let fixture = testing::fixture_app().expect("fixture app");
        let session = testing::fixture_session(&fixture);
        let reads = Rc::new(Cell::new(0));
        let (sim, _root) = testing::open(cx, {
            let reads = reads.clone();
            move |window, cx| {
                let host = CompatibilityHost {
                    reports: Rc::new(Counting(reads)),
                    events: Some(session),
                };
                let page = cx.new(|cx| CompatibilityScreen::new(host, window, cx));
                cx.new(|_| Root { _page: page })
            }
        })
        .expect("open the page");
        sim.render(cx);
        assert_eq!(reads.get(), 1, "the mount reads once");

        fixture
            .app()
            .events()
            .publish(crosshook_app::AppEvent::GameArtChanged);
        sim.render(cx);
        assert_eq!(reads.get(), 1, "an unrelated event changes nothing");

        fixture
            .app()
            .events()
            .publish(crosshook_app::AppEvent::Resync { missed: 2 });
        sim.render(cx);
        assert_eq!(reads.get(), 2, "a lagged bus reads again");
    }
}

use std::future::ready;

use crosshook_view_model::hero::StoreMetadata;
use crosshook_view_model::library::SessionEvent;
use crosshook_view_model::ServiceErrorKind;

use super::*;

struct Port;

impl HeroPort for Port {
    fn load_profile(&self, name: String) -> LocalFuture<Result<HeroProfile, ServiceError>> {
        Box::pin(ready(Ok(HeroProfile {
            game_name: name,
            ..HeroProfile::default()
        })))
    }

    fn load_health(&self, _: String) -> LocalFuture<Result<HeroHealth, ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "metadata store is unavailable",
        ))))
    }

    fn load_metadata(&self, app_id: String) -> LocalFuture<Result<StoreMetadata, ServiceError>> {
        Box::pin(ready(Ok(StoreMetadata {
            available: true,
            name: Some(app_id),
            ..StoreMetadata::default()
        })))
    }
}

async fn run(effect: HeroEffect) -> Option<HeroIntent> {
    HeroEffects::runner(Port).run(effect).await
}

#[gpui::test]
async fn loads_answer_with_their_generation(_: &mut gpui::TestAppContext) {
    assert_eq!(
        run(HeroEffect::LoadProfile {
            generation: 4,
            name: "elden".into(),
        })
        .await,
        Some(HeroIntent::ProfileLoaded {
            generation: 4,
            result: Ok(HeroProfile {
                game_name: "elden".into(),
                ..HeroProfile::default()
            }),
        })
    );
    let Some(HeroIntent::HealthLoaded { generation, result }) = run(HeroEffect::LoadHealth {
        generation: 5,
        name: "elden".into(),
    })
    .await
    else {
        panic!("health answer");
    };
    assert_eq!(generation, 5);
    assert_eq!(result.unwrap_err().kind, ServiceErrorKind::Unavailable);
    let Some(HeroIntent::MetadataLoaded { generation, result }) = run(HeroEffect::LoadMetadata {
        generation: 2,
        app_id: "10".into(),
    })
    .await
    else {
        panic!("metadata answer");
    };
    assert_eq!(generation, 2);
    assert_eq!(result.unwrap().name.as_deref(), Some("10"));
}

#[test]
fn app_events_map_to_hero_intents() {
    assert_eq!(hero_intents(UiEvent::Resync), [HeroIntent::Refresh]);
    assert_eq!(
        hero_intents(UiEvent::ProfilesChanged {
            names: vec!["elden".into()],
            favorite_only: false,
        }),
        [HeroIntent::ProfilesChanged(vec!["elden".into()])]
    );
    // Favorites are metadata only: the hero reads them from the Library.
    assert!(hero_intents(UiEvent::ProfilesChanged {
        names: vec!["elden".into()],
        favorite_only: true,
    })
    .is_empty());
    assert!(hero_intents(UiEvent::Session(SessionEvent::Resync)).is_empty());
    assert!(hero_intents(UiEvent::GameArtChanged).is_empty());
}

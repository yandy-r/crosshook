use super::*;
use crate::testing::Script;

fn request(revision: u64, text: &str, offset: u32) -> Request {
    Request {
        revision,
        filters: Filters {
            text: text.into(),
            ..Filters::default()
        },
        offset,
    }
}

fn row(index: usize) -> Row {
    Row {
        key: ("tap".into(), "/tap".into(), format!("{index}.json")),
        title: format!("Profile {index}"),
        trainer: None,
        compatibility: Some("working".into()),
        loading_mode: Some("source_directory".into()),
        manifest: Some(PathBuf::from(format!("/tap/{index}.json"))),
    }
}

#[test]
fn search_and_refresh_coalesce_while_an_old_page_is_in_flight() {
    let first = request(1, "", 0);
    let next = request(3, "final", 0);
    let _ = Script::new(Browse::default())
        .step(Intent::Refresh, [first.clone()])
        .step(Intent::Filter(request(2, "initial", 0).filters), [])
        .step(Intent::Filter(next.filters.clone()), [])
        .step(
            Intent::Loaded(
                first,
                Ok(Page {
                    rows: vec![row(0)],
                    total: 1,
                    ..Page::default()
                }),
            ),
            [next.clone()],
        )
        .assert_state(|model| assert!(model.rows.is_empty()))
        .step(
            Intent::Loaded(
                next,
                Ok(Page {
                    rows: vec![row(1)],
                    total: 1,
                    offline: true,
                    ..Page::default()
                }),
            ),
            [],
        )
        .assert_state(|model| {
            assert!(model.offline);
            assert_eq!(model.rows.as_slice(), &[row(1)]);
        });
}

#[test]
fn pages_append_without_resetting_loaded_rows() {
    let first = request(1, "", 0);
    let next = request(1, "", 1);
    let _ = Script::new(Browse::default())
        .step(Intent::Refresh, [first.clone()])
        .step(
            Intent::Loaded(
                first,
                Ok(Page {
                    rows: vec![row(0)],
                    total: 2,
                    ..Page::default()
                }),
            ),
            [],
        )
        .step(Intent::More, [next.clone()])
        .step(Intent::More, [])
        .step(
            Intent::Loaded(
                next,
                Ok(Page {
                    rows: vec![row(1)],
                    total: 2,
                    ..Page::default()
                }),
            ),
            [],
        )
        .step(Intent::More, [])
        .assert_state(|model| assert_eq!(model.rows.as_slice(), &[row(0), row(1)]));
}

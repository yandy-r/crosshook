use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::host_tools::{HostToolsSnapshot, ToolDetails};
use crosshook_view_model::testing::host_tools::snapshot;
use crosshook_view_model::ServiceError;
use gpui::{AppContext as _, TestAppContext};

use super::Shell;
use crate::bridge::host_tools::HostToolsPort;
use crate::bridge::LocalFuture;
use crate::platform::clipboard::MemoryClipboard;
use crate::screens::host_tools::{HostToolsHost, REFRESH_ID};
use crate::screens::nag_board::fake::{FakePort, Script};
use crate::screens::nag_board::NagBoardHost;
use crate::shell::Route;
use crate::testing;

struct Cached;

impl HostToolsPort for Cached {
    fn cached(&self) -> LocalFuture<Result<Option<HostToolsSnapshot>, ServiceError>> {
        Box::pin(ready(Ok(Some(snapshot()))))
    }

    fn live(&self) -> LocalFuture<Result<HostToolsSnapshot, ServiceError>> {
        Box::pin(ready(Ok(snapshot())))
    }

    fn details(&self, _: String) -> LocalFuture<Result<ToolDetails, ServiceError>> {
        Box::pin(ready(Ok(ToolDetails::default())))
    }
}

#[gpui::test]
fn host_tools_route_mounts_the_native_page_without_the_classic_handoff(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let session = testing::fixture_session(&app);
    let mut host = testing::fixture_shell_host(&session, None);
    host.nags = Some(NagBoardHost {
        port: Rc::new(FakePort(Rc::new(RefCell::new(Script::default())))),
        events: None,
        links: None,
    });
    host.host_tools = Some(HostToolsHost {
        port: Rc::new(Cached),
        clipboard: Rc::new(MemoryClipboard::default()),
        links: crate::bridge::external_links(&session),
    });
    let (sim, shell) = testing::open_at(cx, (1440., 900.), |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();

    sim.click(cx, "nav.host-tools");
    shell.update(cx, |shell, _| {
        assert_eq!(shell.route(), Route::HostTools);
        assert!(shell.page_hosted());
    });
    assert_eq!(sim.find(cx, REFRESH_ID).label(), Some("Refresh checks"));
    assert!(sim.try_find(cx, super::super::OPEN_CLASSIC_ID).is_none());
}

//! Tab picks as navigation-history locations (M3-08).
//!
//! A tab the user picks (the strip, Ctrl+PgUp/PgDn, the Overview's jump
//! buttons) goes to the shell's [`TabRouter`], which pushes the location and
//! shows it with [`HeroIntent::SelectTab`]. Without a router (tests over the
//! screen alone) the pick is reduced in place, as before.

use std::rc::Rc;

use crosshook_view_model::hero::{HeroIntent, HeroTab, TabStep};
use gpui::{App, Context, Window};

use super::{HeroEvent, HeroScreen};

/// Takes a Hero tab the user picked. The shell defers to the end of the
/// effect cycle, so the hero is not leased when the navigation updates it.
pub type TabRouter = Rc<dyn Fn(HeroTab, &mut Window, &mut App)>;

impl HeroScreen {
    /// Routes the user's tab picks through `router` (the shell's history).
    pub fn set_tab_router(&mut self, router: TabRouter) {
        self.tab_router = Some(router);
    }

    /// The user picked `tab`. Picking the shown Launch options tab again
    /// (Enter or A on the strip) moves focus into it.
    pub fn request_tab(&mut self, tab: HeroTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.vm.tab() == Some(tab) {
            if tab == HeroTab::LaunchOptions {
                cx.emit(HeroEvent::EnterLaunchOptions);
            }
            return;
        }
        match self.tab_router.clone() {
            Some(router) if self.vm.visible_tabs().contains(&tab) => router(tab, window, cx),
            Some(_) => {}
            None => self.send(HeroIntent::SelectTab(tab), cx),
        }
    }

    /// Ctrl+PgUp/PgDn (or LB/RB): the previous or next visible tab, routed
    /// like a pick. The shell keeps focus on the strip when it was there.
    pub fn request_cycle(&mut self, step: TabStep, window: &mut Window, cx: &mut Context<Self>) {
        match (self.tab_router.clone(), self.vm.cycle_target(step)) {
            (Some(router), Some(tab)) if self.vm.tab() != Some(tab) => router(tab, window, cx),
            (Some(_), _) => {}
            (None, _) => self.cycle(step, cx),
        }
    }
}

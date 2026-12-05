use std::{cell::Cell, rc::Rc};

use crosshook_widgets::theme::{
    styles::{self, ButtonSize, ButtonStyle, ButtonVariant},
    Contrast, Theme, ThemeOptions,
};
use gpui::{
    canvas, div, point, px, size, solid_background, Background, Context, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
    VisualTestContext, Window,
};

struct Face {
    style: ButtonStyle,
    enabled: bool,
    foreground: Rc<Cell<Hsla>>,
}

impl Render for Face {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let foreground = self.foreground.clone();
        div().size_full().p_4().child(
            self.style
                .apply(div().id("button"), self.enabled)
                .w(px(160.))
                .h(px(50.))
                .child(canvas(
                    |_, _, _| (),
                    move |_, (), window, _| foreground.set(window.text_style().color),
                )),
        )
    }
}

fn visible(background: Background) -> Option<Background> {
    (!background.is_transparent()).then_some(background)
}

fn colors(cx: &mut VisualTestContext, foreground: &Cell<Hsla>) -> (Option<Background>, Hsla) {
    cx.update(|window, _| {
        let face_size = size(px(160.), px(50.)).scale(window.scale_factor());
        let face = window
            .painted_quads()
            .into_iter()
            .find(|quad| quad.bounds.size == face_size)
            .expect("button face is painted");
        (visible(face.background), foreground.get())
    })
}

#[gpui::test]
fn native_button_faces_apply_their_hover_colors(cx: &mut TestAppContext) {
    for contrast in [Contrast::Standard, Contrast::High] {
        let theme = Theme::new(ThemeOptions {
            contrast,
            ..ThemeOptions::default()
        });
        for variant in ButtonVariant::ALL {
            let style = styles::button(&theme, variant, ButtonSize::Regular);
            let foreground = Rc::new(Cell::new(Hsla::default()));
            let (_, visual) = cx.add_window_view(|_, _| Face {
                style,
                enabled: true,
                foreground: foreground.clone(),
            });
            let rest = (
                visible(solid_background(style.background)),
                style.foreground,
            );
            visual.simulate_mouse_move(point(px(2.), px(2.)), None, Default::default());
            assert_eq!(
                colors(visual, &foreground),
                rest,
                "{contrast:?} {variant:?} rest"
            );

            visual.simulate_mouse_move(point(px(40.), px(30.)), None, Default::default());
            assert_eq!(
                colors(visual, &foreground),
                (
                    visible(solid_background(style.background_hover)),
                    style.foreground_hover
                ),
                "{contrast:?} {variant:?} hover"
            );

            visual.simulate_mouse_move(point(px(2.), px(2.)), None, Default::default());
            assert_eq!(
                colors(visual, &foreground),
                rest,
                "{contrast:?} {variant:?} leave"
            );
        }
    }
}

#[gpui::test]
fn disabled_native_button_keeps_its_rest_colors(cx: &mut TestAppContext) {
    let theme = Theme::new(ThemeOptions::default());
    for variant in ButtonVariant::ALL {
        let style = styles::button(&theme, variant, ButtonSize::Regular);
        let foreground = Rc::new(Cell::new(Hsla::default()));
        let (_, visual) = cx.add_window_view(|_, _| Face {
            style,
            enabled: false,
            foreground: foreground.clone(),
        });
        visual.simulate_mouse_move(point(px(40.), px(30.)), None, Default::default());

        assert_eq!(
            colors(visual, &foreground),
            (
                visible(solid_background(style.background)),
                style.foreground
            ),
            "{variant:?}"
        );
    }
}

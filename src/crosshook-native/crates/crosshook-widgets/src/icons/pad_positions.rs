//! Neutral controller glyphs. The filled mark shows the position of the prompted button.

use gpui::{div, AnyElement, Hsla, IntoElement as _, ParentElement as _, Pixels, Styled as _};

use super::{Icon, PadButton};

pub(super) fn glyph(button: PadButton, size: Pixels, ink: Hsla) -> AnyElement {
    use PadButton::{
        Back, Confirm, ContextMenu, Dpad, LeftBumper, LeftTrigger, RightBumper, RightTrigger,
    };

    // Centers in a 22 px glyph box. Face buttons form a diamond, with triggers above
    // bumpers in the shoulder cluster.
    let face = [(11.0, 4.0), (18.0, 11.0), (11.0, 18.0), (4.0, 11.0)];
    let shoulders = [(6.0, 7.0), (16.0, 7.0), (6.0, 15.0), (16.0, 15.0)];
    let (centers, highlighted, width) = match button {
        ContextMenu => (face, 0, 5.0),
        Back => (face, 1, 5.0),
        Confirm => (face, 2, 5.0),
        LeftTrigger => (shoulders, 0, 8.0),
        RightTrigger => (shoulders, 1, 8.0),
        LeftBumper => (shoulders, 2, 8.0),
        RightBumper => (shoulders, 3, 8.0),
        Dpad => {
            return Icon::XboxDpad
                .element()
                .size(size)
                .text_color(ink)
                .into_any_element();
        }
    };
    let height = 5.0;
    let scale = |units: f32| size * (units / 22.0);
    div()
        .relative()
        .flex_none()
        .size(size)
        .children(centers.into_iter().enumerate().map(|(index, (x, y))| {
            let mark = div()
                .absolute()
                .left(scale(x - width / 2.0))
                .top(scale(y - height / 2.0))
                .w(scale(width))
                .h(scale(height))
                .rounded_full()
                .border_1()
                .border_color(ink);
            if index == highlighted {
                mark.bg(ink)
            } else {
                mark
            }
        }))
        .into_any_element()
}

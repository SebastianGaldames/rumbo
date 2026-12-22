//! The square with the app's logo shown while Rumbo starts. It opens first,
//! the main window is built right after the logo is drawn, and the logo
//! goes away as soon as the main window has drawn its first frame: no wait
//! is added, it shows only as long as starting takes.

use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

/// Side of the square, in pixels.
const SIZE: f32 = 220.0;

pub struct Splash;

impl Render for Splash {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .text_color(theme.foreground)
            .child(img(crate::icons::APP_ICON_LARGE).size(px(96.0)).flex_none())
            .child(div().text_xl().font_weight(FontWeight::BOLD).child("Rumbo"))
    }
}

/// The splash window's options: a square in the middle of the screen,
/// without a title bar, out of the taskbar.
pub fn options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(SIZE), px(SIZE)),
            cx,
        ))),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        focus: false,
        ..Default::default()
    }
}

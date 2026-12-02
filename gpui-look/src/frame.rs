//! Windows' frames: the title bar of a window drawing its own (GNOME's header bar, COSMIC's), and
//! the options of a window opened over the app's main one.

use std::sync::Arc;

use gpui_kit::component::{ActiveTheme, TitleBar, WindowButtonPictures, WindowCornerRadius, top_corners};
use gpui_kit::*;

/// The app's id and window icon, for its dialog windows; the app sets it at its start.
#[derive(Clone)]
pub struct AppWindow {
    /// The desktop file's name on Linux, where the compositor finds the icon by it.
    pub app_id: SharedString,
    /// For X11 and KWin's Wayland.
    pub icon: Option<Arc<image::RgbaImage>>,
}

impl Global for AppWindow {}

/// Menus behind a ☰ button in a title bar of the app's own, as GNOME's apps; a menu bar elsewhere.
pub fn own_title_bar() -> bool {
    cfg!(any(target_os = "linux", target_os = "freebsd")) && desktop_look::theme::on_gnome()
}

/// The window draws its frame.
pub fn own_frame(window: &Window) -> bool {
    matches!(window.window_decorations(), Decorations::Client { .. })
}

/// For windows drawing their own frame: any on GNOME's Wayland, the main one for its ☰ button.
pub fn title_bar(title: impl Into<SharedString>, window: &Window, cx: &mut App) -> Option<TitleBar> {
    if !own_frame(window) {
        return None;
    }
    // The window buttons as GTK draws them, from the desktop's icon theme.
    if !cx.has_global::<WindowButtonPictures>()
        && let Some(pictures) = desktop_look::theme::window_buttons()
    {
        let pictures = pictures.clone().map(|path| path.to_string_lossy().into_owned().into());
        cx.set_global(WindowButtonPictures(pictures));
        // Their fill from the installed libadwaita's stylesheet, as GNOME's apps; none on COSMIC.
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if let Some(look) = desktop_look::adwaita::window_buttons().filter(|_| !desktop_look::theme::on_cosmic()) {
            cx.set_global(gpui_kit::component::WindowButtonLook { fill: look.fill, radius: look.radius.map(px), padding: px(look.padding) });
        }
    }
    let title = div().min_w_0().truncate().font_weight(FontWeight::BOLD).child(title.into());
    let title = div().absolute().inset_0().px(px(140.)).flex().items_center().justify_center().child(title);
    let mut bar = TitleBar::new().child(title);
    // COSMIC's: as tall as its own, on the window's fill, close 24 px from the edge.
    if desktop_look::theme::on_cosmic() {
        return Some(bar.h(px(36.)).pr(px(7.)).border_b_0().bg(gpui_kit::transparent_black()));
    }
    // As tall as GTK's, its top corners the window's.
    if let Some(header) = desktop_look::theme::header_bar() {
        let (top_left, top_right) = top_corners(window, cx);
        let color = header.color(cx.theme().mode.is_dark(), window.is_window_active());
        bar = bar.h(px(header.height)).rounded_tl(top_left).rounded_tr(top_right).bg(rgb(color));
    }
    Some(bar)
}

/// The window's top corners as the GTK theme rounds them, before a window opens.
pub fn round_corners(cx: &mut App) {
    if let Some(header) = desktop_look::theme::header_bar() {
        cx.set_global(WindowCornerRadius(px(header.radius)));
    }
}

/// A child of the app's main window at `bounds` on `display`: Wayland lets no app place windows,
/// so the compositor centres it.
pub fn over_main_window(title: String, bounds: WindowBounds, display: Option<DisplayId>, cx: &App) -> WindowOptions {
    let app = cx.try_global::<AppWindow>();
    WindowOptions {
        window_bounds: Some(bounds),
        display_id: display,
        window_decorations: Some(match own_title_bar() {
            true => WindowDecorations::Client,
            false => WindowDecorations::Server,
        }),
        kind: match cx.compositor_name() {
            "Wayland" => WindowKind::Floating,
            _ => WindowKind::Normal,
        },
        // Windows: its caption drawn by the app (`dialogs::window::caption`).
        titlebar: Some(TitlebarOptions { title: Some(title.into()), appears_transparent: cfg!(windows), ..Default::default() }),
        app_id: app.map(|app| app.app_id.to_string()),
        icon: app.and_then(|app| app.icon.clone()),
        ..Default::default()
    }
}

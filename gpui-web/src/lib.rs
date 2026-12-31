//! Chromium as a GPUI view, for HTML that has to look and edit as in a browser.
//!
//! The page is opened from a string and cut off from the network: pictures come from the app. Links are reported to the app, never followed. It should forbid scripts itself (a
//! `Content-Security-Policy` of `script-src 'none'`); the app's own, run with [`WebView::run`], still work
//! and answer through `gpuiWeb(text)`, which arrives as [`WebViewEvent::Message`].
mod browser;
#[cfg(target_os = "macos")]
mod mac;
mod tiles;

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, CursorStyle, ElementInputHandler,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, KeyBinding, KeyDownEvent, KeyUpEvent,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, NoAction, Pixels,
    Point, ScrollEvent, UTF16Selection, WeakEntity, Window, canvas, div, px,
};

const CONTEXT: &str = "WebView";
const PIXELS_PER_LINE: f32 = 40.;
// How long the page is drawn at every frame of the screen after the app did something to it, or it changed.
const AFTER_INPUT: Duration = Duration::from_millis(500);
const AFTER_CHANGE: Duration = Duration::from_millis(100);
// How often otherwise, for what a page starts by itself, as a blinking caret.
const IDLE: Duration = Duration::from_millis(100);
// The clipboard's HTML as gpui-pre-linux (patched) shares it with other programs.
const HTML_MARK: &str = "text/html\n";

/// First thing in `main`: Chromium starts this program again for its helper processes, which end in here.
pub fn run_subprocess() {
    browser::run_subprocess()
}

/// Once at the start, after `gpui_kit::init`. Chromium itself starts with the first view.
pub fn init(cx: &mut App) {
    // GPUI Kit's own keys go to the page while it has the focus.
    #[cfg(not(target_os = "macos"))]
    let keys = [
        "tab",
        "shift-tab",
        "ctrl-c",
        "ctrl-x",
        "ctrl-v",
        "ctrl-a",
        "ctrl-z",
        "ctrl-shift-z",
    ];
    #[cfg(target_os = "macos")]
    let keys = [
        "tab",
        "shift-tab",
        "cmd-c",
        "cmd-x",
        "cmd-v",
        "cmd-a",
        "cmd-z",
        "cmd-shift-z",
    ];
    cx.bind_keys(keys.map(|key| KeyBinding::new(key, NoAction {}, Some(CONTEXT))));
    cx.on_app_quit(|_| {
        browser::shutdown();
        async {}
    })
    .detach();
}

pub use browser::Pictures;

pub enum WebViewEvent {
    /// The page is there and takes scripts.
    Loaded,
    /// What the page passed to `gpuiWeb(text)`.
    Message(String),
    /// A picture without text was pasted.
    PastedImage(gpui_kit::Image),
    /// A link was clicked, or the page itself tried to go there.
    Link(String),
    /// The PDF asked for with [`WebView::print_pdf`] is written, or could not be.
    Printed(bool),
    /// Chromium's process for the page ended; open a new view.
    Crashed,
}

pub struct WebView {
    browser: cef::Browser,
    surface: browser::SharedSurface,
    focus: FocusHandle,
    focused: bool,
    origin: Rc<Cell<Point<Pixels>>>,
    // Until when the page is drawn in step with the screen.
    lively: Cell<Instant>,
    // When the screen's next frame was asked for, while it is awaited.
    awaiting: Option<Instant>,
    frames: u32,
    // The screen's rate, as told to Chromium.
    rate: i32,
    drawn: Instant,
    cursor: CursorStyle,
    // Touchpad scroll too small to send yet: CEF takes whole pixels.
    scrolled: (f32, f32),
    // Text the input method is still composing.
    marked: Option<String>,
    told_loaded: bool,
    hidden: Cell<bool>,
}

thread_local! {
    // None until the first view starts the pump.
    static VIEWS: RefCell<Option<Vec<WeakEntity<WebView>>>> = const { RefCell::new(None) };
}

// Runs Chromium's work, one task for all views, and brings them what came of it.
fn pump_views(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            browser::work(cx.background_executor()).await;
            // Chromium's shutdown, run as the app quits, turns the run loop and so wakes this up while the
            // app is still taken: updating a view then would panic.
            if !browser::running() {
                break;
            }
            // Outside any update: CEF's callbacks only touch the surfaces.
            browser::pump();
            let views = VIEWS.with_borrow(|views| views.clone().unwrap_or_default());
            for view in views {
                if view.update(cx, |view, cx| view.sync(cx)).is_err() {
                    VIEWS.with_borrow_mut(|views| {
                        views
                            .iter_mut()
                            .for_each(|views| views.retain(|known| *known != view))
                    });
                }
            }
        }
    })
    .detach();
}

impl EventEmitter<WebViewEvent> for WebView {}

impl Focusable for WebView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl WebView {
    /// `data` is a folder for Chromium's own files, one per app. None when Chromium cannot start.
    pub fn open(
        html: &str,
        data: &Path,
        pictures: Pictures,
        cx: &mut App,
    ) -> Option<gpui_kit::Entity<Self>> {
        if !browser::start(data, cx.reduce_motion()) {
            return None;
        }
        let surface = browser::SharedSurface::default();
        // shortcut: Chromium takes about 2 MB in an address; put large content in with `run` once loaded.
        let url = format!(
            "data:text/html;charset=utf-8;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(html)
        );
        let browser = browser::open(&url, surface.clone(), pictures)?;
        let view = cx.new(|cx| {
            cx.on_release(|this: &mut Self, cx| {
                let images = this.surface.borrow_mut().tiles.take_all();
                images
                    .into_iter()
                    .for_each(|image| cx.drop_image(image, None));
            })
            .detach();
            Self {
                browser,
                surface,
                focus: cx.focus_handle(),
                focused: false,
                origin: Rc::default(),
                lively: Cell::new(Instant::now() + AFTER_INPUT),
                awaiting: None,
                frames: 0,
                rate: 0,
                drawn: Instant::now(),
                cursor: CursorStyle::Arrow,
                scrolled: (0., 0.),
                marked: None,
                told_loaded: false,
                hidden: Cell::default(),
            }
        });
        let first = VIEWS.with_borrow_mut(|views| {
            let first = views.is_none();
            views.get_or_insert_default().push(view.downgrade());
            first
        });
        if first {
            pump_views(cx);
        }
        Some(view)
    }

    /// Runs a script of the app's in the page.
    pub fn run(&self, script: &str) {
        self.stir(AFTER_INPUT);
        browser::run_script(&self.browser, script)
    }

    /// Puts HTML in place of the selection, as typed: one step to undo.
    pub fn insert_html(&self, html: &str) {
        self.run(&format!(
            "document.execCommand('insertHTML', false, {})",
            quoted(html)
        ))
    }

    /// The selection to the clipboard.
    pub fn copy(&self) {
        self.run(&format!("{COPY}(false)"))
    }

    /// Whether the page is out of sight, so it is not drawn for nobody.
    pub fn hide(&self, hidden: bool) {
        if self.hidden.replace(hidden) != hidden {
            browser::hide(&self.browser, hidden);
            self.stir(AFTER_INPUT);
        }
    }

    /// Writes the page as a PDF on A4; [`WebViewEvent::Printed`] tells when it is there.
    pub fn print_pdf(&self, path: &Path) {
        browser::print_pdf(&self.browser, path, self.surface.clone())
    }

    fn stir(&self, time: Duration) {
        self.lively
            .set(self.lively.get().max(Instant::now() + time));
    }

    // One picture of the page for each frame of the screen while something moves: on a timer of its own
    // Chromium drifts against the screen, and a scroll stands still at one frame and jumps at the next.
    fn beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A window out of sight gets no frames, one closed never answers.
        let waits = self
            .awaiting
            .is_some_and(|since| since.elapsed() < AFTER_INPUT);
        if waits || self.hidden.get() || Instant::now() > self.lively.get() {
            return;
        }
        self.awaiting = Some(Instant::now());
        cx.on_next_frame(window, |this, window, cx| {
            this.awaiting = None;
            this.frames = this.frames.wrapping_add(1);
            let screen = window
                .refresh_interval(cx)
                .map_or(60., |time| 1. / time.as_secs_f32());
            let rate = screen.round() as i32;
            if std::mem::replace(&mut this.rate, rate) != rate {
                browser::frame_rate(&this.browser, rate);
            }
            let every = this.surface.borrow().tiles.every(screen);
            if this.frames.is_multiple_of(every) {
                this.draw();
            }
            this.beat(window, cx);
        });
    }

    fn draw(&mut self) {
        self.drawn = Instant::now();
        if !self.hidden.get() {
            browser::draw(&self.browser);
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        if self.drawn.elapsed() > IDLE {
            self.draw();
        }
        if self.awaiting.is_none() && !self.hidden.get() && Instant::now() < self.lively.get() {
            // Rendering starts the beat.
            cx.notify();
        }
        let mut surface = self.surface.borrow_mut();
        let (old, cursor) = (surface.tiles.take_old(), surface.cursor);
        let (loaded, crashed) = (surface.loaded, std::mem::take(&mut surface.crashed));
        let (messages, links) = (
            std::mem::take(&mut surface.messages),
            std::mem::take(&mut surface.links),
        );
        let printed = surface.printed.take();
        drop(surface);
        if let Some(written) = printed {
            cx.emit(WebViewEvent::Printed(written));
        }
        if loaded && !std::mem::replace(&mut self.told_loaded, true) {
            cx.emit(WebViewEvent::Loaded);
        }
        if crashed {
            cx.emit(WebViewEvent::Crashed);
        }
        for message in messages {
            match message.strip_prefix(COPIED) {
                Some(copied) => copy(copied, cx),
                None => cx.emit(WebViewEvent::Message(message)),
            }
        }
        links
            .into_iter()
            .for_each(|link| cx.emit(WebViewEvent::Link(link)));
        if std::mem::replace(&mut self.cursor, cursor) != cursor {
            cx.notify();
        }
        if let Some(old) = old {
            old.into_iter().for_each(|image| cx.drop_image(image, None));
            self.stir(AFTER_CHANGE);
            cx.notify();
        }
    }

    fn local(&self, position: Point<Pixels>) -> Point<Pixels> {
        position - self.origin.get()
    }

    fn key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let command = if cfg!(target_os = "macos") {
            held.platform
        } else {
            held.control
        };
        if command && !held.alt {
            // The clipboard is the app's: off-screen Chromium does not reach Wayland's.
            match key {
                "c" | "x" => return self.run(&format!("{COPY}({})", key == "x")),
                "v" => return self.paste_clipboard(held.shift, cx),
                // On a Mac these come from the menu bar, which off-screen Chromium has none of.
                "z" if held.shift && cfg!(target_os = "macos") => {
                    return self.run("document.execCommand('redo')");
                }
                // The browser's own, not the page's, where nothing is edited.
                "a" => return self.run("document.execCommand('selectAll')"),
                "b" | "i" | "u" | "z" if cfg!(target_os = "macos") => {
                    let command = match key {
                        "b" => "bold",
                        "i" => "italic",
                        "u" => "underline",
                        _ => "undo",
                    };
                    return self.run(&format!("document.execCommand('{command}')"));
                }
                _ => {}
            }
        }
        browser::key(&self.browser, &event.keystroke, false);
        // These arrive as keys; as text from the input method they would come twice.
        if matches!(key, "enter" | "tab" | "backspace") {
            cx.stop_propagation();
        }
    }

    fn paste_clipboard(&self, plain: bool, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let html = item
            .metadata()
            .and_then(|metadata| metadata.strip_prefix(HTML_MARK))
            .filter(|_| !plain);
        match (html, item.text()) {
            // The page's own paste handler, if it has one, cleans it.
            (Some(html), text) => self.run(&format!(
                "{PASTE}({}, {})",
                quoted(html),
                quoted(&text.unwrap_or_default())
            )),
            (None, Some(text)) => self.run(&format!(
                "document.execCommand('insertText', false, {})",
                quoted(&text)
            )),
            (None, None) => {
                if let Some(image) = item.into_entries().find_map(|entry| match entry {
                    ClipboardEntry::Image(image) => Some(image),
                    _ => None,
                }) {
                    cx.emit(WebViewEvent::PastedImage(image));
                }
            }
        }
    }
}

const COPIED: &str = "\u{1}copied\u{1}";
// The selection as HTML and text to the app, cut out of the page when asked.
const COPY: &str = "((cut) => { const s = getSelection(); if (!s.rangeCount || s.isCollapsed) return; \
    const r = s.getRangeAt(0), d = document.createElement('div'); let c = r.cloneContents(); \
    for (let n = r.commonAncestorContainer; n; n = n.parentElement) { if (n.nodeType !== 1) continue; \
    if (n.isContentEditable !== n.parentElement?.isContentEditable || !getComputedStyle(n).display.startsWith('inline')) \
    break; const w = n.cloneNode(false); w.append(c); c = w; } d.append(c); \
    gpuiWeb('\\u0001copied\\u0001' + JSON.stringify([s.toString(), d.innerHTML])); \
    if (cut) document.execCommand('delete'); })";
const PASTE: &str = "((html, text) => { const data = new DataTransfer(); data.setData('text/html', html); \
    data.setData('text/plain', text); const at = document.activeElement || document.body; \
    if (at.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))) \
    document.execCommand('insertHTML', false, html); })";

fn copy(copied: &str, cx: &mut App) {
    if let Ok((text, html)) = serde_json::from_str::<(String, String)>(copied) {
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
            text,
            format!("{HTML_MARK}{html}"),
        ));
    }
}

/// A text as a JavaScript string literal.
pub fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

impl Drop for WebView {
    fn drop(&mut self) {
        browser::close(&self.browser);
        // Closing takes a few turns of CEF's loop, which this view no longer runs.
        (0..10).for_each(|_| browser::pump());
    }
}

// Text comes from the platform's input method: accents, dead keys, emoji and Asian scripts alike.
impl EntityInputHandler for WebView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        // The page keeps the real one; an input method only needs to know there is a caret.
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|text| 0..text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if self.marked.take().is_some() {
            browser::finish_composing(&self.browser);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.touched(window, cx);
        // As keys, a run of typing is one step to undo; a composed text has to end its composition.
        match self.marked.take() {
            None if text.chars().all(|c| c.len_utf16() == 1) => {
                browser::characters(&self.browser, text)
            }
            _ => browser::commit(&self.browser, text),
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.touched(window, cx);
        let end = text.encode_utf16().count();
        browser::compose(&self.browser, text, selected.unwrap_or(end..end));
        self.marked = (!text.is_empty()).then(|| text.to_string());
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        element: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let at = self.surface.borrow().composing?;
        Some(Bounds::new(element.origin + at.origin, at.size))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for WebView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page's caret shows only while it is told it has the focus.
        let focused = self.focus.is_focused(window);
        if std::mem::replace(&mut self.focused, focused) != focused {
            browser::focus(&self.browser, focused);
        }
        self.beat(window, cx);
        let painted = self.surface.clone();
        let (surface, page, origin) = (
            self.surface.clone(),
            self.browser.clone(),
            self.origin.clone(),
        );
        let (view, focus) = (cx.entity(), self.focus.clone());
        // Gives the page the size the layout gave the view.
        let measure = canvas(
            move |bounds: Bounds<Pixels>, window, _| {
                origin.set(bounds.origin);
                let size = (
                    f32::from(bounds.size.width) as i32,
                    f32::from(bounds.size.height) as i32,
                );
                let size = (size.0, size.1, window.scale_factor());
                let mut surface = surface.borrow_mut();
                if (surface.width, surface.height, surface.scale) != size {
                    (surface.width, surface.height, surface.scale) = size;
                    drop(surface);
                    browser::resized(&page);
                }
                bounds
            },
            move |_, bounds, window, cx| {
                painted.borrow().tiles.paint(bounds, window);
                window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx)
            },
        )
        .absolute()
        .size_full();
        let mut root = div()
            .id("webview")
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor(self.cursor)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .child(measure)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.key_down(event, cx);
                this.touched(window, cx);
            }))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, _| {
                browser::key(&this.browser, &event.keystroke, true)
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.touched(window, cx);
                let at = this.local(event.position);
                browser::mouse_move(
                    &this.browser,
                    at,
                    &event.modifiers,
                    event.pressed_button,
                    false,
                );
            }))
            .on_mouse_exit(cx.listener(|this, event: &MouseExitEvent, _, _| {
                let at = this.local(event.position);
                browser::mouse_move(
                    &this.browser,
                    at,
                    &event.modifiers,
                    event.pressed_button,
                    true,
                );
            }))
            .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.touched(window, cx);
                let at = this.local(event.position);
                browser::mouse_button(
                    &this.browser,
                    event.button,
                    at,
                    &event.modifiers,
                    false,
                    event.click_count,
                );
            }))
            // A selection dragged out of the view still ends in the page.
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, _| this.released(event)),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                this.scroll(event);
                this.touched(window, cx);
            }));
        root.interactivity()
            .on_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, _| this.released(event)));
        root
    }
}

impl WebView {
    fn touched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stir(AFTER_INPUT);
        self.beat(window, cx);
    }

    fn released(&self, event: &MouseUpEvent) {
        let at = self.local(event.position);
        browser::mouse_button(
            &self.browser,
            event.button,
            at,
            &event.modifiers,
            true,
            event.click_count,
        );
    }

    fn scroll(&mut self, event: &ScrollEvent) {
        let delta = event.delta.pixel_delta(px(PIXELS_PER_LINE));
        let (x, y) = (
            self.scrolled.0 + f32::from(delta.x),
            self.scrolled.1 + f32::from(delta.y),
        );
        self.scrolled = (x.fract(), y.fract());
        if x.trunc() != 0. || y.trunc() != 0. {
            browser::scroll(
                &self.browser,
                self.local(event.position),
                &event.modifiers,
                x as i32,
                y as i32,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn quotes_text_for_a_script() {
        assert_eq!(super::quoted("a\"b\\c\n"), r#""a\"b\\c\n""#);
    }
}

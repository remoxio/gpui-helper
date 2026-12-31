// CEF off-screen: Chromium paints into a buffer the view shows. Its messages are pumped from GPUI's
// main thread, so every browser-side callback here arrives there, while `pump` runs.
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc as StdRc;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use cef::{args::Args, *};
use gpui_kit::{Bounds, Pixels, point, px, size};

const MESSAGE: &str = "gpuiWeb";
// cef names this type on the other systems only.
#[cfg(target_os = "macos")]
type CursorHandle = *mut u8;

// What the callbacks leave for the view.
#[derive(Default)]
pub struct Surface {
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub tiles: crate::tiles::Tiles,
    pub cursor: gpui_kit::CursorStyle,
    pub loaded: bool,
    pub crashed: bool,
    // Whether the last PDF asked for was written.
    pub printed: Option<bool>,
    pub messages: Vec<String>,
    pub links: Vec<String>,
    // Where the text being composed is, for the input method's window.
    pub composing: Option<Bounds<Pixels>>,
}

/// A picture's type and bytes by its address; asked on Chromium's threads, where it may take its time.
pub type Pictures = Arc<dyn Fn(&str) -> Option<(String, Vec<u8>)> + Send + Sync>;

#[derive(Default)]
struct Served {
    kind: String,
    bytes: Vec<u8>,
    at: usize,
}

pub type SharedSurface = StdRc<RefCell<Surface>>;

fn args() -> Args {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    Args::new()
}

// CEF starts this program again for its renderer, GPU and network processes: those end in here.
pub fn run_subprocess() {
    #[cfg(target_os = "macos")]
    if !crate::mac::load() {
        // Not in an app bundle: `start` says no, and the app goes on without Chromium.
        return STARTED.set(Some(false));
    }
    let args = args();
    if args
        .as_cmd_line()
        .is_some_and(|line| line.has_switch(Some(&"type".into())) == 1)
    {
        let mut app = OffscreenApp::new(false);
        std::process::exit(execute_process(
            Some(args.as_main_args()),
            Some(&mut app),
            std::ptr::null_mut(),
        ));
    }
}

thread_local! {
    static STARTED: Cell<Option<bool>> = const { Cell::new(None) };
}

// Once per run; false when Chromium cannot start.
pub fn start(data: &Path, still: bool) -> bool {
    STARTED.get().unwrap_or_else(|| {
        #[cfg(target_os = "macos")]
        crate::mac::join_application();
        let args = args();
        let settings = Settings {
            windowless_rendering_enabled: 1,
            external_message_pump: 1,
            // Its own folder, so two apps with CEF do not hand each other their pages. Pages keep nothing in it.
            root_cache_path: data.to_string_lossy().as_ref().into(),
            log_severity: LogSeverity::ERROR,
            // GPUI's programs handle Ctrl+C themselves.
            disable_signal_handlers: 1,
            ..Default::default()
        };
        let mut app = OffscreenApp::new(still);
        let started = initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(&mut app),
            std::ptr::null_mut(),
        ) == 1;
        STARTED.set(Some(started));
        started
    })
}

// When Chromium next wants to run, told from any of its threads, and who waits for that.
static SCHEDULE: Mutex<(Option<Instant>, Option<Waker>)> = Mutex::new((None, None));
// Chromium does not announce all of its work: it is run at least this often.
const LONGEST_WAIT: Duration = Duration::from_millis(33);
// Room for the app between two runs.
const SHORTEST_WAIT: Duration = Duration::from_millis(1);

// Until Chromium has something to do.
pub async fn work(executor: &gpui_kit::BackgroundExecutor) {
    executor.timer(SHORTEST_WAIT).await;
    let latest = Instant::now() + LONGEST_WAIT;
    loop {
        let mut due = latest;
        if let Some(at) = SCHEDULE.lock().unwrap_or_else(PoisonError::into_inner).0 {
            due = due.min(at);
        }
        let left = due.saturating_duration_since(Instant::now());
        if left.is_zero() {
            SCHEDULE.lock().unwrap_or_else(PoisonError::into_inner).0 = None;
            return;
        }
        // Woken early by a new schedule, or in time.
        let mut timer = std::pin::pin!(executor.timer(left));
        std::future::poll_fn(|cx| {
            let mut schedule = SCHEDULE.lock().unwrap_or_else(PoisonError::into_inner);
            if schedule.0.is_some_and(|at| at < due) {
                return Poll::Ready(());
            }
            schedule.1 = Some(cx.waker().clone());
            timer.as_mut().poll(cx)
        })
        .await;
    }
}

pub fn pump() {
    if running() {
        do_message_loop_work();
    }
}

// False before Chromium started and from the start of `shutdown` on.
pub fn running() -> bool {
    STARTED.get() == Some(true)
}

pub fn shutdown() {
    if STARTED.replace(Some(false)) == Some(true) {
        cef::shutdown();
    }
}

pub fn open(url: &str, surface: SharedSurface, pictures: Pictures) -> Option<Browser> {
    let window = WindowInfo {
        windowless_rendering_enabled: 1,
        // It draws when `draw` says so.
        external_begin_frame_enabled: 1,
        ..Default::default()
    };
    let settings = BrowserSettings::default();
    let mut client = OffscreenClient::new(
        Render::new(surface.clone()),
        Display::new(surface.clone()),
        Load::new(surface.clone()),
        Requests::new(surface.clone(), pictures),
        Lifespan::new(surface.clone()),
        Menu::new(),
        surface,
    );
    browser_host_create_browser_sync(
        Some(&window),
        Some(&mut client),
        Some(&url.into()),
        Some(&settings),
        None,
        None,
    )
}

fn with_host(browser: &Browser, run: impl FnOnce(BrowserHost)) {
    if let Some(host) = browser.host() {
        run(host)
    }
}

pub fn close(browser: &Browser) {
    with_host(browser, |host| host.close_browser(1))
}

// A page not shown is not drawn either: its moving pictures would go on for nobody.
pub fn hide(browser: &Browser, hidden: bool) {
    with_host(browser, |host| host.was_hidden(hidden as _))
}

// On A4, unless the page asks for another size.
pub fn print_pdf(browser: &Browser, path: &Path, surface: SharedSurface) {
    let settings = PdfPrintSettings {
        print_background: 1,
        scale: 1.,
        paper_width: 8.27,
        paper_height: 11.69,
        prefer_css_page_size: 1,
        ..Default::default()
    };
    let path = path.to_string_lossy();
    with_host(browser, |host| {
        host.print_to_pdf(
            Some(&path.as_ref().into()),
            Some(&settings),
            Some(&mut Printed::new(surface)),
        )
    })
}

pub fn focus(browser: &Browser, focused: bool) {
    with_host(browser, |host| host.set_focus(focused as _))
}

pub fn resized(browser: &Browser) {
    with_host(browser, |host| {
        host.notify_screen_info_changed();
        host.was_resized();
    })
}

// Runs in the page whatever its Content-Security-Policy says, so the page itself may forbid all scripts.
pub fn run_script(browser: &Browser, script: &str) {
    if let Some(frame) = browser.main_frame() {
        frame.execute_java_script(Some(&script.into()), None, 0);
    }
}

pub fn mouse_move(
    browser: &Browser,
    position: gpui_kit::Point<Pixels>,
    modifiers: &gpui_kit::Modifiers,
    pressed: Option<gpui_kit::MouseButton>,
    leave: bool,
) {
    // The pressed button is what makes Chromium take the move as a drag.
    let event = mouse_event(position, event_flags(modifiers) | button_flag(pressed));
    with_host(browser, |host| {
        host.send_mouse_move_event(Some(&event), leave as _)
    })
}

pub fn mouse_button(
    browser: &Browser,
    button: gpui_kit::MouseButton,
    position: gpui_kit::Point<Pixels>,
    modifiers: &gpui_kit::Modifiers,
    up: bool,
    clicks: usize,
) {
    use gpui_kit::MouseButton;
    let button = match button {
        MouseButton::Left => MouseButtonType::LEFT,
        MouseButton::Middle => MouseButtonType::MIDDLE,
        MouseButton::Right => MouseButtonType::RIGHT,
        _ => return,
    };
    let event = mouse_event(position, event_flags(modifiers));
    with_host(browser, |host| {
        host.send_mouse_click_event(Some(&event), button, up as _, clicks as _)
    })
}

/// The screen's; Chromium draws no faster than this, however often it is asked.
pub fn frame_rate(browser: &Browser, rate: i32) {
    with_host(browser, |host| host.set_windowless_frame_rate(rate))
}

/// Has Chromium draw what changed, its animations as they are at this moment.
pub fn draw(browser: &Browser) {
    with_host(browser, |host| host.send_external_begin_frame())
}

pub fn scroll(
    browser: &Browser,
    position: gpui_kit::Point<Pixels>,
    modifiers: &gpui_kit::Modifiers,
    x: i32,
    y: i32,
) {
    let event = mouse_event(position, event_flags(modifiers));
    with_host(browser, |host| {
        host.send_mouse_wheel_event(Some(&event), x, y)
    })
}

// The key itself; the text it types comes separately, from the input method.
pub fn key(browser: &Browser, keystroke: &gpui_kit::Keystroke, up: bool) {
    #[cfg(not(target_os = "macos"))]
    let (native_key_code, character) = match keystroke.key.as_str() {
        "enter" => (0, 0x0D),
        "tab" => (0, 0x09),
        "backspace" => (0, 0x08),
        _ => (0, 0),
    };
    // Chromium reads the Mac's own code and character of a key, not the Windows one.
    #[cfg(target_os = "macos")]
    let (native_key_code, character) = crate::mac::key_code(&keystroke.key);
    let mut event = KeyEvent {
        type_: if up {
            KeyEventType::KEYUP
        } else {
            KeyEventType::RAWKEYDOWN
        },
        modifiers: event_flags(&keystroke.modifiers),
        windows_key_code: windows_key_code(&keystroke.key),
        native_key_code,
        character,
        unmodified_character: character,
        ..Default::default()
    };
    with_host(browser, |host| {
        host.send_key_event(Some(&event));
        let command =
            keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform;
        if !up && matches!(keystroke.key.as_str(), "enter" | "tab" | "backspace") && !command {
            event.type_ = KeyEventType::CHAR;
            host.send_key_event(Some(&event));
        }
    })
}

pub fn characters(browser: &Browser, text: &str) {
    with_host(browser, |host| {
        for unit in text.encode_utf16() {
            let event = KeyEvent {
                type_: KeyEventType::CHAR,
                windows_key_code: unit.into(),
                character: unit,
                unmodified_character: unit,
                ..Default::default()
            };
            host.send_key_event(Some(&event));
        }
    })
}

const NOWHERE: Range = Range {
    from: u32::MAX,
    to: u32::MAX,
};

pub fn commit(browser: &Browser, text: &str) {
    with_host(browser, |host| {
        host.ime_commit_text(Some(&text.into()), Some(&NOWHERE), 0)
    })
}

pub fn compose(browser: &Browser, text: &str, selected: std::ops::Range<usize>) {
    let whole = Range {
        from: 0,
        to: text.encode_utf16().count() as u32,
    };
    let line = CompositionUnderline {
        range: whole,
        color: 0xFF00_0000,
        ..Default::default()
    };
    let selected = Range {
        from: selected.start as u32,
        to: selected.end as u32,
    };
    with_host(browser, |host| {
        host.ime_set_composition(
            Some(&text.into()),
            Some(&[line]),
            Some(&NOWHERE),
            Some(&selected),
        )
    })
}

pub fn finish_composing(browser: &Browser) {
    with_host(browser, |host| host.ime_finish_composing_text(0))
}

// The Windows virtual-key code of a GPUI key, which Chromium goes by.
fn windows_key_code(key: &str) -> i32 {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.clone().next())
        && c.is_ascii_alphanumeric()
    {
        return c.to_ascii_uppercase() as i32;
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<i32>().ok())
        && (1..=24).contains(&n)
    {
        return 0x6F + n;
    }
    match key {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0D,
        "escape" => 0x1B,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2D,
        "delete" => 0x2E,
        _ => 0,
    }
}

fn mouse_event(position: gpui_kit::Point<gpui_kit::Pixels>, modifiers: u32) -> MouseEvent {
    MouseEvent {
        x: position.x.as_f32() as i32,
        y: position.y.as_f32() as i32,
        modifiers,
    }
}

// The flags are u32 on Linux and i32 on Windows.
#[allow(clippy::unnecessary_cast)]
fn event_flags(modifiers: &gpui_kit::Modifiers) -> u32 {
    use sys::cef_event_flags_t as F;
    let mut flags = 0;
    if modifiers.shift {
        flags |= F::EVENTFLAG_SHIFT_DOWN.0;
    }
    if modifiers.control {
        flags |= F::EVENTFLAG_CONTROL_DOWN.0;
    }
    if modifiers.alt {
        flags |= F::EVENTFLAG_ALT_DOWN.0;
    }
    if modifiers.platform {
        flags |= F::EVENTFLAG_COMMAND_DOWN.0;
    }
    flags as u32
}

#[allow(clippy::unnecessary_cast)]
fn button_flag(button: Option<gpui_kit::MouseButton>) -> u32 {
    use gpui_kit::MouseButton;
    use sys::cef_event_flags_t as F;
    match button {
        Some(MouseButton::Left) => F::EVENTFLAG_LEFT_MOUSE_BUTTON.0 as u32,
        Some(MouseButton::Middle) => F::EVENTFLAG_MIDDLE_MOUSE_BUTTON.0 as u32,
        Some(MouseButton::Right) => F::EVENTFLAG_RIGHT_MOUSE_BUTTON.0 as u32,
        _ => 0,
    }
}

fn cursor_style(cursor: CursorType) -> gpui_kit::CursorStyle {
    use gpui_kit::CursorStyle as C;
    match cursor {
        CursorType::HAND => C::PointingHand,
        CursorType::IBEAM => C::IBeam,
        CursorType::VERTICALTEXT => C::IBeamCursorForVerticalLayout,
        CursorType::CROSS => C::Crosshair,
        CursorType::GRAB => C::OpenHand,
        CursorType::GRABBING | CursorType::MOVE => C::ClosedHand,
        CursorType::EASTRESIZE => C::ResizeRight,
        CursorType::WESTRESIZE => C::ResizeLeft,
        CursorType::EASTWESTRESIZE => C::ResizeLeftRight,
        CursorType::NORTHRESIZE => C::ResizeUp,
        CursorType::SOUTHRESIZE => C::ResizeDown,
        CursorType::NORTHSOUTHRESIZE => C::ResizeUpDown,
        CursorType::NORTHEASTRESIZE
        | CursorType::SOUTHWESTRESIZE
        | CursorType::NORTHEASTSOUTHWESTRESIZE => C::ResizeUpRightDownLeft,
        CursorType::NORTHWESTRESIZE
        | CursorType::SOUTHEASTRESIZE
        | CursorType::NORTHWESTSOUTHEASTRESIZE => C::ResizeUpLeftDownRight,
        CursorType::COLUMNRESIZE => C::ResizeColumn,
        CursorType::ROWRESIZE => C::ResizeRow,
        CursorType::NOTALLOWED | CursorType::NODROP => C::OperationNotAllowed,
        CursorType::ALIAS => C::DragLink,
        CursorType::COPY => C::DragCopy,
        CursorType::CONTEXTMENU => C::ContextualMenu,
        _ => C::Arrow,
    }
}

wrap_app! {
    struct OffscreenApp {
        // Less motion wanted: no gliding scroll, and pages are told.
        still: bool,
    }

    impl App {
        fn on_before_command_line_processing(&self, _process: Option<&CefString>, line: Option<&mut CommandLine>) {
            let Some(line) = line else { return };
            line.append_switch(Some(&"no-startup-window".into()));
            if self.still {
                line.append_switch(Some(&"disable-smooth-scrolling".into()));
                line.append_switch(Some(&"force-prefers-reduced-motion".into()));
            }
            // Mail never needs WebGL, and nothing here may ask the network on its own.
            line.append_switch(Some(&"disable-3d-apis".into()));
            line.append_switch(Some(&"disable-background-networking".into()));
            line.append_switch(Some(&"disable-component-update".into()));
            // Chromium itself reaches nothing, neither for a mail nor for Google's services; the app gets the pictures.
            line.append_switch(Some(&"no-proxy-server".into()));
            line.append_switch_with_value(Some(&"host-resolver-rules".into()), Some(&"MAP * ~NOTFOUND".into()));
            // The app has its own secrets; Chromium must not ask the desktop's keyring for one.
            line.append_switch_with_value(Some(&"password-store".into()), Some(&"basic".into()));
            line.append_switch(Some(&"use-mock-keychain".into()));
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(Renderer::new())
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(Process::new())
        }
    }
}

wrap_browser_process_handler! {
    struct Process {}

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            let at = Instant::now() + Duration::from_millis(delay_ms.max(0) as u64);
            let mut schedule = SCHEDULE.lock().unwrap_or_else(PoisonError::into_inner);
            schedule.0 = Some(schedule.0.map_or(at, |known| known.min(at)));
            let waker = schedule.1.take();
            drop(schedule);
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }
}

wrap_pdf_print_callback! {
    struct Printed {
        surface: SharedSurface,
    }

    impl PdfPrintCallback {
        fn on_pdf_print_finished(&self, _path: Option<&CefString>, ok: ::std::os::raw::c_int) {
            self.surface.borrow_mut().printed = Some(ok == 1);
        }
    }
}

// In the renderer process: `gpuiWeb(text)` reaches the app.
wrap_render_process_handler! {
    struct Renderer {}

    impl RenderProcessHandler {
        fn on_context_created(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            let Some(frame) = frame.filter(|frame| frame.is_main() == 1) else { return };
            let Some(window) = context.and_then(|context| context.global()) else { return };
            let mut send = Tell::new(frame.clone());
            let mut function = v8_value_create_function(Some(&MESSAGE.into()), Some(&mut send));
            window.set_value_bykey(Some(&MESSAGE.into()), function.as_mut(), Default::default());
        }
    }
}

wrap_v8_handler! {
    struct Tell {
        frame: Frame,
    }

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _result: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> ::std::os::raw::c_int {
            let text = arguments.and_then(|list| list.first()?.as_ref()).filter(|value| value.is_string() == 1);
            let message = process_message_create(Some(&MESSAGE.into()));
            let (Some(text), Some(mut message)) = (text, message) else { return 0 };
            if let Some(list) = message.argument_list() {
                list.set_string(0, Some(&CefString::from(&text.string_value())));
            }
            self.frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}

wrap_render_handler! {
    struct Render {
        surface: SharedSurface,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let surface = self.surface.borrow();
                // CEF wants a view that is not empty.
                (rect.width, rect.height) = (surface.width.max(1), surface.height.max(1));
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> ::std::os::raw::c_int {
            let Some(info) = info else { return 0 };
            info.device_scale_factor = self.surface.borrow().scale.max(0.1);
            1
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            kind: PaintElementType,
            _dirty: Option<&[Rect]>,
            buffer: *const u8,
            width: ::std::os::raw::c_int,
            height: ::std::os::raw::c_int,
        ) {
            // shortcut: <select> lists are not drawn; add them if a page needs one.
            if kind != PaintElementType::default() || buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            // SAFETY: CEF gives width × height BGRA pixels, valid during this call.
            let pixels = unsafe { std::slice::from_raw_parts(buffer, width as usize * height as usize * 4) };
            self.surface.borrow_mut().tiles.update(width as usize, height as usize, pixels);
        }

        fn on_ime_composition_range_changed(
            &self,
            _browser: Option<&mut Browser>,
            _selected: Option<&Range>,
            characters: Option<&[Rect]>,
        ) {
            let at = |v: i32| px(v as f32);
            self.surface.borrow_mut().composing = characters
                .and_then(|list| list.last())
                .map(|rect| Bounds::new(point(at(rect.x), at(rect.y)), size(at(rect.width), at(rect.height))));
        }
    }
}

wrap_display_handler! {
    struct Display {
        surface: SharedSurface,
    }

    impl DisplayHandler {
        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: CursorHandle,
            kind: CursorType,
            _custom: Option<&CursorInfo>,
        ) -> ::std::os::raw::c_int {
            self.surface.borrow_mut().cursor = cursor_style(kind);
            1
        }
    }
}

wrap_load_handler! {
    struct Load {
        surface: SharedSurface,
    }

    impl LoadHandler {
        fn on_load_end(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _status: ::std::os::raw::c_int,
        ) {
            if frame.is_some_and(|frame| frame.is_main() == 1) {
                self.surface.borrow_mut().loaded = true;
            }
        }
    }
}

wrap_life_span_handler! {
    struct Lifespan {
        surface: SharedSurface,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _id: ::std::os::raw::c_int,
            url: Option<&CefString>,
            _name: Option<&CefString>,
            _disposition: WindowOpenDisposition,
            _gesture: ::std::os::raw::c_int,
            _features: Option<&PopupFeatures>,
            _window: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra: Option<&mut Option<DictionaryValue>>,
            _no_script: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            // Never a window of its own; the app decides what a link does.
            self.surface.borrow_mut().links.extend(url.map(|url| url.to_string()));
            1
        }
    }
}

wrap_context_menu_handler! {
    struct Menu {}

    impl ContextMenuHandler {
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            if let Some(model) = model {
                model.clear();
            }
        }
    }
}

wrap_request_handler! {
    struct Requests {
        surface: SharedSurface,
        pictures: Pictures,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _gesture: ::std::os::raw::c_int,
            _redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // The page opened first stays; anything after it is a link for the app.
            let mut surface = self.surface.borrow_mut();
            if surface.loaded {
                surface.links.extend(request.map(|request| CefString::from(&request.url()).to_string()));
            }
            surface.loaded as _
        }

        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _navigation: ::std::os::raw::c_int,
            _download: ::std::os::raw::c_int,
            _initiator: Option<&CefString>,
            _disable: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            // On CEF's network thread: the surface must not be touched here.
            Some(Resources::new(self.pictures.clone()))
        }

        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            _status: TerminationStatus,
            _code: ::std::os::raw::c_int,
            _reason: Option<&CefString>,
        ) {
            self.surface.borrow_mut().crashed = true;
        }
    }
}

wrap_resource_request_handler! {
    struct Resources {
        pictures: Pictures,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let allowed = request.is_some_and(|request| {
                let own = CefString::from(&request.url()).to_string().starts_with("data:");
                own || request.resource_type() == ResourceType::IMAGE
            });
            if allowed { ReturnValue::CONTINUE } else { ReturnValue::CANCEL }
        }

        fn resource_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let own = CefString::from(&request?.url()).to_string().starts_with("data:");
            (!own).then(|| PictureHandler::new(self.pictures.clone(), Arc::default()))
        }
    }
}

wrap_resource_handler! {
    struct PictureHandler {
        pictures: Pictures,
        served: Arc<Mutex<Served>>,
    }

    impl ResourceHandler {
        fn open(
            &self,
            request: Option<&mut Request>,
            handled: Option<&mut ::std::os::raw::c_int>,
            _callback: Option<&mut Callback>,
        ) -> ::std::os::raw::c_int {
            if let Some(handled) = handled {
                *handled = 1;
            }
            let url = request.map(|request| CefString::from(&request.url()).to_string());
            let Some((kind, bytes)) = url.and_then(|url| (self.pictures)(&url)) else { return 0 };
            *self.served.lock().unwrap() = Served { kind, bytes, at: 0 };
            1
        }

        fn response_headers(
            &self,
            response: Option<&mut Response>,
            length: Option<&mut i64>,
            _redirect: Option<&mut CefString>,
        ) {
            let served = self.served.lock().unwrap();
            if let Some(response) = response {
                response.set_status(200);
                response.set_mime_type(Some(&served.kind.as_str().into()));
            }
            if let Some(length) = length {
                *length = served.bytes.len() as i64;
            }
        }

        fn read(
            &self,
            out: *mut u8,
            room: ::std::os::raw::c_int,
            read: Option<&mut ::std::os::raw::c_int>,
            _callback: Option<&mut ResourceReadCallback>,
        ) -> ::std::os::raw::c_int {
            let mut served = self.served.lock().unwrap();
            let left = &served.bytes[served.at..];
            let count = left.len().min(room.max(0) as usize);
            // SAFETY: CEF gives `room` writable bytes at `out`.
            unsafe { std::ptr::copy_nonoverlapping(left.as_ptr(), out, count) };
            served.at += count;
            if let Some(read) = read {
                *read = count as _;
            }
            (count > 0) as _
        }
    }
}

wrap_client! {
    struct OffscreenClient {
        render: RenderHandler,
        display: DisplayHandler,
        load: LoadHandler,
        requests: RequestHandler,
        lifespan: LifeSpanHandler,
        menu: ContextMenuHandler,
        surface: SharedSurface,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.render.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.display.clone())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.load.clone())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.requests.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.lifespan.clone())
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(self.menu.clone())
        }

        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _source: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let Some(list) = message.and_then(|message| message.argument_list()) else { return 0 };
            self.surface.borrow_mut().messages.push(CefString::from(&list.string(0)).to_string());
            1
        }
    }
}

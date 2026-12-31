// A reply to an HTML mail in Chromium: `cargo run -p gpui-web --example mail [mail.html]`.
// With `--check` it opens no window, edits the reply itself and exits with 0 when all came back right.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::component::button::Button;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Entity, Subscription, Window, WindowBounds, WindowOptions, div, px, size,
};
use gpui_web::{WebView, WebViewEvent, quoted};

// No script may run, whatever the mail holds; the app's own are let through by Chromium itself.
const PAGE: &str = r#"<!DOCTYPE html><html><head><meta http-equiv="Content-Security-Policy"
content="default-src 'none'; img-src data: http: https: cid:; style-src 'unsafe-inline'">
<style>body { margin: 0; font: 15px Arial, sans-serif } #editor { min-height: 100vh; padding: 12px; outline: none;
box-sizing: border-box } blockquote { margin: 12px 0; padding-left: 12px; border-left: 3px solid #ccc }</style>
</head><body><div id="editor" contenteditable="true"></div></body></html>"#;

const EDIT: &str = "document.execCommand('insertText', false, 'árvíztűrő 日本 😀'); \
    document.execCommand('bold'); document.execCommand('insertText', false, 'bold'); setTimeout(report, 2000)";
const CHECKS: [&str; 5] = [
    "bold;\\\">bold</span>",
    "árvíztűrő 日本 😀",
    "\"unchanged\":true",
    "\"pictures\":[120,300,300,",
    "\"hostile\":false",
];

fn checking() -> bool {
    std::env::args().any(|arg| arg == "--check")
}

struct Mail {
    page: Option<Entity<WebView>>,
    pictures: Arc<AtomicBool>,
    status: String,
    _events: Option<Subscription>,
}

impl Mail {
    fn new(cx: &mut Context<Self>) -> Self {
        let check = checking();
        let mail = std::env::args()
            .nth(1)
            .and_then(|file| std::fs::read_to_string(file).ok());
        let mail = mail.unwrap_or_else(|| include_str!("mail.html").to_string());
        let pictures = Arc::new(AtomicBool::new(check));
        let allowed = pictures.clone();
        // Stands in for the app's own picture loading and its rules.
        let load = move |url: &str| {
            println!("asked for {url}");
            let color = if url.starts_with("cid:") {
                "orange"
            } else {
                "green"
            };
            let svg = format!(
                "<svg xmlns='http://www.w3.org/2000/svg'><rect width='999' height='999' fill='{color}'/></svg>"
            );
            allowed
                .load(Ordering::Relaxed)
                .then(|| ("image/svg+xml".to_string(), svg.into_bytes()))
        };
        let page = WebView::open(
            PAGE,
            &std::env::temp_dir().join("gpui-web-example"),
            Arc::new(load),
            cx,
        );
        let events = page.as_ref().map(|page| {
            cx.subscribe(page, move |this, page, event, cx| {
                match event {
                    WebViewEvent::Loaded => {
                        let page = page.read(cx);
                        page.run(include_str!("editor.js"));
                        page.run(&format!(
                            "openReply('On Wed 2026-12-30, Northwind wrote:', {})",
                            quoted(&mail)
                        ));
                        if check {
                            page.run(EDIT);
                        }
                    }
                    WebViewEvent::Message(message) if check => {
                        println!("{message}");
                        let wrong = CHECKS.iter().find(|part| !message.contains(*part));
                        println!(
                            "{}",
                            wrong.map_or("ok".into(), |part| format!("missing: {part}"))
                        );
                        std::process::exit(wrong.is_some() as i32);
                    }
                    WebViewEvent::Message(message) => {
                        println!("{message}");
                        this.status = message.chars().take(160).collect();
                    }
                    WebViewEvent::Link(link) => this.status = format!("Link: {link}"),
                    WebViewEvent::Printed(_) => {}
                    WebViewEvent::PastedImage(_) => this.status = "A picture was pasted.".into(),
                    WebViewEvent::Crashed => this.status = "The page's process ended.".into(),
                }
                cx.notify();
            })
        });
        let status = if page.is_some() {
            ""
        } else {
            "Chromium did not start."
        };
        Self {
            page,
            pictures,
            status: status.into(),
            _events: events,
        }
    }

    fn script(&self, script: &str, cx: &App) {
        if let Some(page) = &self.page {
            page.read(cx).run(script);
        }
    }
}

impl Render for Mail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let command = |name: &'static str, script: &'static str| {
            Button::new(name)
                .label(name)
                .on_click(cx.listener(move |this, _, _, cx| this.script(script, cx)))
        };
        let pictures = Button::new("pictures").label("Web pictures").on_click(cx.listener(|this, _, _, cx| {
            this.pictures.fetch_not(Ordering::Relaxed);
            this.script("document.querySelectorAll('img').forEach(i => { const s = i.src; i.src = ''; i.src = s; })", cx);
        }));
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .p_2()
                    .gap_2()
                    .child(command("Bold", "document.execCommand('bold')"))
                    .child(command("Undo", "document.execCommand('undo')"))
                    .child(pictures)
                    .child(command("Read HTML", "report()"))
                    .child(div().text_sm().truncate().child(self.status.clone())),
            )
            .child(div().flex_1().min_h_0().children(self.page.clone()))
    }
}

fn main() {
    gpui_web::run_subprocess();
    if checking() {
        return gpui_kit::platform::headless().run(|cx: &mut App| {
            gpui_web::init(cx);
            let mail = cx.new(Mail::new);
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(20))
                    .await;
                eprintln!(
                    "No answer. {}",
                    mail.read_with(cx, |mail, _| mail.status.clone())
                );
                std::process::exit(2);
            })
            .detach();
        });
    }
    gpui_kit::application().run(|cx: &mut App| {
        gpui_kit::init(cx);
        gpui_web::init(cx);
        let bounds = Bounds::centered(None, size(px(1000.), px(760.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(Mail::new)).expect("a window");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    });
}

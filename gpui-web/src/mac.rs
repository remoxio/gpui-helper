// What Chromium wants on macOS: its framework loaded from the app bundle, the sandbox in its helper apps,
// and an NSApplication that tells whether it is handling an event.
use std::ffi::{CStr, c_char};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use cef::{args::Args, library_loader::LibraryLoader, sandbox::Sandbox};
use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, Imp, ProtocolBuilder, Sel};
use objc2::{class, msg_send, sel};

const FRAMEWORK: &str = "Chromium Embedded Framework.framework/Chromium Embedded Framework";

// Loads the framework; in a helper app after entering the sandbox. False outside an app bundle.
pub fn load() -> bool {
    let Ok(program) = std::env::current_exe() else {
        return false;
    };
    let helper = program
        .file_name()
        .is_some_and(|name| name.to_string_lossy().contains(" Helper"));
    let frameworks = if helper { "../../.." } else { "../Frameworks" };
    if !program
        .parent()
        .is_some_and(|dir| dir.join(frameworks).join(FRAMEWORK).exists())
    {
        return false;
    }
    if helper {
        let mut sandbox = Sandbox::new();
        sandbox.initialize(Args::new().as_main_args());
        std::mem::forget(sandbox);
    }
    let framework = LibraryLoader::new(&program, helper);
    let loaded = framework.load();
    // Stays loaded until the process ends.
    std::mem::forget(framework);
    loaded
}

static HANDLING: AtomicBool = AtomicBool::new(false);
static SEND_EVENT: OnceLock<Imp> = OnceLock::new();

type SendEvent = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

unsafe extern "C-unwind" fn is_handling(_: *mut AnyObject, _: Sel) -> Bool {
    Bool::new(HANDLING.load(Ordering::Relaxed))
}

unsafe extern "C-unwind" fn set_handling(_: *mut AnyObject, _: Sel, handling: Bool) {
    HANDLING.store(handling.as_bool(), Ordering::Relaxed);
}

unsafe extern "C-unwind" fn send_event(this: *mut AnyObject, name: Sel, event: *mut AnyObject) {
    let before = HANDLING.swap(true, Ordering::Relaxed);
    if let Some(original) = SEND_EVENT.get() {
        // SAFETY: the implementation of sendEvent: found below, called with its own arguments.
        unsafe { std::mem::transmute::<Imp, SendEvent>(*original)(this, name, event) };
    }
    HANDLING.store(before, Ordering::Relaxed);
}

// GPUI made its NSApplication already, so its class learns CefAppProtocol while running.
pub fn join_application() {
    // SAFETY: on the main thread, with methods of the signatures given beside them.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let class = (*app).class() as *const AnyClass as *mut AnyClass;
        let add = |name: Sel, method: Imp, types: &CStr| {
            ffi::class_replaceMethod(class, name, method, types.as_ptr() as *const c_char);
        };
        if let Some(original) = (*class).instance_method(sel!(sendEvent:)) {
            let _ = SEND_EVENT.set(original.implementation());
            add(
                sel!(sendEvent:),
                std::mem::transmute::<SendEvent, Imp>(send_event),
                c"v@:@",
            );
        }
        type Is = unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool;
        type Set = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, Bool);
        add(
            sel!(isHandlingSendEvent),
            std::mem::transmute::<Is, Imp>(is_handling),
            c"B@:",
        );
        add(
            sel!(setHandlingSendEvent:),
            std::mem::transmute::<Set, Imp>(set_handling),
            c"v@:B",
        );
        for name in [c"CrAppProtocol", c"CrAppControlProtocol", c"CefAppProtocol"] {
            let protocol =
                AnyProtocol::get(name).or_else(|| Some(ProtocolBuilder::new(name)?.register()));
            if let Some(protocol) = protocol {
                ffi::class_addProtocol(class, protocol);
            }
        }
    }
}

// A key's code on Apple's keyboards, and the character AppKit gives it.
pub fn key_code(key: &str) -> (i32, u16) {
    #[rustfmt::skip]
    const LETTERS: [(char, i32); 36] = [
        ('a', 0), ('s', 1), ('d', 2), ('f', 3), ('h', 4), ('g', 5), ('z', 6), ('x', 7), ('c', 8), ('v', 9),
        ('b', 11), ('q', 12), ('w', 13), ('e', 14), ('r', 15), ('y', 16), ('t', 17), ('1', 18), ('2', 19),
        ('3', 20), ('4', 21), ('6', 22), ('5', 23), ('9', 25), ('7', 26), ('8', 28), ('0', 29), ('o', 31),
        ('u', 32), ('i', 34), ('p', 35), ('l', 37), ('j', 38), ('k', 40), ('n', 45), ('m', 46),
    ];
    match key {
        "enter" => (36, 0x0D),
        "tab" => (48, 0x09),
        "space" => (49, 0x20),
        "backspace" => (51, 0x7F),
        "escape" => (53, 0x1B),
        "home" => (115, 0xF729),
        "pageup" => (116, 0xF72C),
        "delete" => (117, 0xF728),
        "end" => (119, 0xF72B),
        "pagedown" => (121, 0xF72D),
        "left" => (123, 0xF702),
        "right" => (124, 0xF703),
        "down" => (125, 0xF701),
        "up" => (126, 0xF700),
        _ => {
            let letter = LETTERS
                .iter()
                .find(|(letter, _)| key.len() == 1 && key.starts_with(*letter));
            letter.map_or((0, 0), |(letter, code)| (*code, *letter as u16))
        }
    }
}

//! The desktop's settings, icon theme and XDG folders, as GNOME, KDE, Xfce, COSMIC and others keep them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

// --- Icons -----------------------------------------------------------------

/// An icon's file in the icon theme (or hicolor), nearest 32 px or scalable; or the path given.
pub fn icon(name: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|p| p.is_file());
    }
    // Looked up anew in another icon theme.
    static FOUND: crate::theme::LookCache<Mutex<HashMap<String, Option<PathBuf>>>> = crate::theme::LookCache::new();
    let found = FOUND.get(Default::default);
    if let Some(known) = found.lock().ok()?.get(name) {
        return known.clone();
    }
    let bases: Vec<PathBuf> = dirs::home_dir().map(|home| home.join(".icons")).into_iter().chain(data_dirs().into_iter().map(|d| d.join("icons"))).collect();
    let mut themes = vec![icon_theme()];
    let mut path = None;
    let mut at = 0;
    while path.is_none() && at < themes.len() && at < 8 {
        let theme = themes[at].clone();
        let index = bases.iter().find_map(|base| fs::read_to_string(base.join(&theme).join("index.theme")).ok()).unwrap_or_default();
        let value = |key: &str| index.lines().find_map(|line| line.strip_prefix(key)).unwrap_or_default().to_owned();
        let mut folders: Vec<String> = value("Directories=").split(',').map(|d| d.trim().to_owned()).filter(|d| !d.is_empty()).collect();
        // Scalable first, then the sizes nearest 32.
        folders.sort_by_key(|dir| match dir.contains("scalable") {
            true => 0,
            false => 1 + dir.split(|c: char| !c.is_ascii_digit()).find_map(|n| n.parse::<i32>().ok()).map_or(999, |n| (n - 32).abs()),
        });
        let theme = &theme;
        path = folders.iter().flat_map(|dir| bases.iter().map(move |base| base.join(theme).join(dir))).find_map(|dir| {
            ["svg", "png"].iter().map(|ext| dir.join(format!("{name}.{ext}"))).find(|p| p.is_file())
        });
        for parent in value("Inherits=").split(',').map(str::trim).filter(|p| !p.is_empty()) {
            if !themes.iter().any(|t| t == parent) {
                themes.push(parent.into());
            }
        }
        if at == themes.len() - 1 && !themes.iter().any(|t| t == "hicolor") {
            themes.push("hicolor".into());
        }
        at += 1;
    }
    let path = path.or_else(|| {
        let pixmaps = data_dirs().into_iter().map(|d| d.join("pixmaps"));
        pixmaps.flat_map(|dir| ["svg", "png"].map(|ext| dir.join(format!("{name}.{ext}")))).find(|p| p.is_file())
    });
    found.lock().ok()?.insert(name.to_owned(), path.clone());
    path
}

/// KDE's icon theme, Xfce's, COSMIC's, GNOME's, Cinnamon's, MATE's; hicolor where none is set.
fn icon_theme() -> String {
    static THEME: crate::theme::LookCache<String> = crate::theme::LookCache::new();
    THEME
        .get(|| {
            let desktops = desktops();
            let on = |name: &str| desktops.iter().any(|d| d == name);
            let found = match () {
                _ if on("kde") => Some(kde_setting("Icons", "Theme").unwrap_or_else(|| "breeze".into())),
                _ if on("xfce") => xfce_setting("IconThemeName"),
                _ if on("cosmic") => Some(crate::theme::cosmic_icon_theme()),
                _ => crate::theme::interface_setting("icon-theme"),
            };
            found.unwrap_or_else(|| "hicolor".into())
        })
        .clone()
}

/// Whether the Wayland compositor blurs on request (ext-background-effect-v1 or KWin's).
pub fn compositor_blurs() -> bool {
    static BLURS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BLURS.get_or_init(|| std::env::var_os("WAYLAND_DISPLAY").is_some() && ask_compositor().unwrap_or(false))
}

fn ask_compositor() -> Option<bool> {
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::wl_registry::WlRegistry;
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::{
        Capability, Event, ExtBackgroundEffectManagerV1,
    };
    struct Blurs(bool);
    impl Dispatch<WlRegistry, GlobalListContents> for Blurs {
        fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as wayland_client::Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }
    impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Blurs {
        fn event(blurs: &mut Self, _: &ExtBackgroundEffectManagerV1, event: Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            if let Event::Capabilities { flags } = event {
                blurs.0 = flags.into_result().is_ok_and(|flags| flags.contains(Capability::Blur));
            }
        }
    }
    let connection = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Blurs>(&connection).ok()?;
    // KWin before 6.8 offers its own, while its blur effect is on.
    let kwin = globals.contents().with_list(|list| list.iter().any(|global| global.interface == "org_kde_kwin_blur_manager"));
    if kwin {
        return Some(true);
    }
    let manager: ExtBackgroundEffectManagerV1 = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
    let mut blurs = Blurs(false);
    queue.roundtrip(&mut blurs).ok()?;
    manager.destroy();
    Some(blurs.0)
}

/// A key of kdeglobals' group.
pub fn kde_setting(group: &str, key: &str) -> Option<String> {
    let text = fs::read_to_string(dirs::config_dir()?.join("kdeglobals")).ok()?;
    crate::theme::ini(&text, group, key).filter(|v| !v.is_empty()).map(str::to_owned)
}

/// Xfce's xsettings value: xfconfd's (its files lag), else the user's file, else the distro's.
pub fn xfce_setting(name: &str) -> Option<String> {
    let group = if name.ends_with("FontName") { "Gtk" } else { "Net" };
    let asked = Command::new("xfconf-query").args(["-c", "xsettings", "-p", &format!("/{group}/{name}")]).stderr(Stdio::null()).output();
    if let Some(value) = asked.ok().filter(|done| done.status.success()).map(|done| String::from_utf8_lossy(&done.stdout).trim().to_owned()) {
        return Some(value).filter(|value| !value.is_empty());
    }
    config_dirs().iter().find_map(|dir| {
        let text = fs::read_to_string(dir.join("xfce4/xfconf/xfce-perchannel-xml/xsettings.xml")).ok()?;
        let doc = roxmltree::Document::parse(&text).ok()?;
        let node = doc.descendants().find(|n| n.attribute("name") == Some(name))?;
        node.attribute("value").filter(|v| !v.is_empty()).map(str::to_owned)
    })
}


// --- XDG folders -------------------------------------------------------------

/// XDG_CURRENT_DESKTOP's names, lower case: `ubuntu:GNOME` is ubuntu and gnome.
pub fn desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').map(str::to_lowercase).filter(|d| !d.is_empty()).collect()
}

pub fn data_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    unique(dirs::data_dir().into_iter().chain(std::env::split_paths(&system)))
}

pub fn config_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_CONFIG_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
    unique(dirs::config_dir().into_iter().chain(std::env::split_paths(&system)))
}

fn unique(dirs: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    dirs.filter(|dir| !dir.as_os_str().is_empty() && seen.insert(dir.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prints whether this Wayland compositor blurs on request: `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn asks_the_compositor() {
        let started = std::time::Instant::now();
        println!("blurs: {:?} in {:?}", ask_compositor(), started.elapsed());
    }
}

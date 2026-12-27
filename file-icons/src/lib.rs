//! File icons by a VS Code file icon theme, the bundled Material Icon Theme, served as GPUI assets:
//! an app's `AssetSource` hands `material/…` and `material-dark/…` paths to `load`.

use std::collections::HashMap;
use std::sync::OnceLock;

use std::borrow::Cow;

use gpui_kit::{Hsla, Rgba, rgb};
use serde_json::Value;

pub struct IconTheme {
    /// Icon id to its SVG's file name.
    files: HashMap<String, String>,
    dark: Names,
    /// Overrides for light themes.
    light: Names,
    file: String,
    folder: String,
}

/// Lowercase names to icon ids.
#[derive(Default)]
struct Names {
    file_names: HashMap<String, String>,
    file_extensions: HashMap<String, String>,
    folder_names: HashMap<String, String>,
}

include!(concat!(env!("OUT_DIR"), "/svgs.rs"));

/// The asset path of `name`'s icon (a folder's when `is_dir`), for `img`.
pub fn asset(name: &str, is_dir: bool, dark: bool) -> String {
    let icon = material().icon(name, is_dir, !dark);
    match dark {
        true => format!("material-dark/{icon}"),
        false => format!("material/{icon}"),
    }
}

/// An icon asset's SVG, for an app's `AssetSource`; `None` when `path` is not one of `asset`'s.
pub fn load(path: &str) -> Option<Cow<'static, [u8]>> {
    let (name, dark) = match (path.strip_prefix("material/"), path.strip_prefix("material-dark/")) {
        (Some(name), _) => (name, false),
        (_, Some(name)) => (name, true),
        _ => return None,
    };
    let svg = SVGS[SVGS.binary_search_by_key(&name, |(name, _)| name).ok()?].1;
    Some(match dark {
        true => Cow::Owned(for_dark(std::str::from_utf8(svg).ok()?).into_bytes()),
        false => Cow::Borrowed(svg),
    })
}

/// Colours under 4.5:1 on VS Code's #1e1e1e lightened until they pass, hue and saturation kept.
fn for_dark(svg: &str) -> String {
    const GROUND: f32 = 0.0130;
    let luminance = |c: Rgba| {
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    };
    let shows = |c: Rgba| (luminance(c) + 0.05) / (GROUND + 0.05) >= 4.5;
    let lighter = |hex: &str| {
        let full: String = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect(),
            _ => hex.to_owned(),
        };
        let mut colour = rgb(u32::from_str_radix(&full, 16).ok()?);
        let mut hsl = Hsla::from(colour);
        while !shows(colour) && hsl.l < 0.95 {
            hsl.l += 0.01;
            colour = hsl.to_rgb();
        }
        let byte = |v: f32| (v * 255.).round() as u8;
        Some(format!("{:02x}{:02x}{:02x}", byte(colour.r), byte(colour.g), byte(colour.b)))
    };
    // Its colours are all `="#rrggbb"` or `="#rgb"` (fill, stroke, stop-color); `url(#a)` is none.
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find("=\"#") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        let hex = after.split('"').next().unwrap_or_default();
        let colour = matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit());
        match colour.then(|| lighter(hex)).flatten() {
            Some(new) => {
                out.push_str(&new);
                rest = &after[hex.len()..];
            }
            None => rest = after,
        }
    }
    out.push_str(rest);
    out
}

pub fn material() -> &'static IconTheme {
    static THEME: OnceLock<IconTheme> = OnceLock::new();
    THEME.get_or_init(|| {
        let json = include_str!("../material-icon-theme/material-icons.json");
        IconTheme::parse(&serde_json::from_str(json).expect("bundled icon theme parses"))
    })
}

impl IconTheme {
    // shortcut: no `languageIds` (no language detection) or `highContrast` overrides.
    fn parse(json: &Value) -> Self {
        let files = json["iconDefinitions"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(id, def)| {
                let path = def["iconPath"].as_str()?;
                Some((id.clone(), path.rsplit('/').next()?.to_owned()))
            })
            .collect();
        let text = |key: &str| json[key].as_str().unwrap_or_default().to_owned();
        Self {
            files,
            dark: Names::parse(json),
            light: Names::parse(&json["light"]),
            file: text("file"),
            folder: text("folder"),
        }
    }

    /// An entry's SVG icon as VS Code picks it: by name, then extensions longest first.
    pub fn icon(&self, name: &str, is_dir: bool, light: bool) -> &str {
        let name = name.to_lowercase();
        let find = |pick: &dyn Fn(&Names) -> Option<&String>| {
            light
                .then(|| pick(&self.light))
                .flatten()
                .or_else(|| pick(&self.dark))
        };
        let id = if is_dir {
            find(&|n| n.folder_names.get(&name)).unwrap_or(&self.folder)
        } else {
            find(&|n| n.file_names.get(&name))
                .or_else(|| {
                    name.match_indices('.')
                        .find_map(|(dot, _)| find(&|n| n.file_extensions.get(&name[dot + 1..])))
                })
                .unwrap_or(&self.file)
        };
        self.files.get(id).map_or("", String::as_str)
    }
}

impl Names {
    fn parse(json: &Value) -> Self {
        let map = |key: &str| -> HashMap<String, String> {
            json[key]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(name, id)| Some((name.to_lowercase(), id.as_str()?.to_owned())))
                .collect()
        };
        Self {
            file_names: map("fileNames"),
            file_extensions: map("fileExtensions"),
            folder_names: map("folderNames"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_the_icons() {
        assert_eq!(asset("Report.PDF", false, false), "material/pdf.svg");
        assert!(load("material/pdf.svg").is_some());
        assert!(load("material-dark/pdf.svg").is_some());
        assert!(load("material/none.svg").is_none() && load("icons/x.svg").is_none());
    }

    #[test]
    fn picks_material_icons() {
        let theme = material();
        let icon = |name, is_dir| theme.icon(name, is_dir, false);
        assert_eq!(
            icon("README.md", false),
            "readme.svg",
            "file name before extension"
        );
        assert_eq!(
            icon("app.spec.ts", false),
            "test-ts.svg",
            "longest extension first"
        );
        assert_eq!(icon("backup.tar.gz", false), "zip.svg");
        assert_eq!(icon("photo.JPG", false), "image.svg");
        assert_eq!(icon("no-such-kind.qqq", false), "file.svg");
        assert_eq!(icon("Downloads", true), "folder-download.svg");
        assert_eq!(icon("whatever", true), "folder.svg");
        assert_eq!(theme.icon("page.jinja", false, true), "jinja_light.svg");
        assert_eq!(theme.icon("page.jinja", false, false), "jinja.svg");
        for name in [theme.file.as_str(), theme.folder.as_str()] {
            assert!(theme.files.contains_key(name));
        }
    }
}

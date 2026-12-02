//! The desktop's look for an app that draws its own controls: light or dark, colours, fonts,
//! the control style (Breeze, Windows 11, libadwaita), window buttons and title bars, and on
//! Linux the toolkit's own drawings (Qt, GTK 3, libadwaita) by the `desktop-look-*` helpers.

pub mod theme;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod adwaita;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod desktop;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod toolkit_style;

// Sirona Mail patch: formatted text beside the plain, as browsers and office
// programs put it there. It rides in the string entry's metadata after MARK.

use gpui::{ClipboardEntry, ClipboardItem};

pub(crate) const HTML: &str = "text/html";
pub const MARK: &str = "text/html\n";

pub(crate) fn html_of(item: &ClipboardItem) -> Option<&str> {
    match item.entries() {
        [ClipboardEntry::String(text)] => text.metadata.as_deref()?.strip_prefix(MARK),
        _ => None,
    }
}

// The plain text with the HTML that came with it; Firefox writes UTF-16 with a byte order mark.
pub(crate) fn with_html(text: String, html: Option<Vec<u8>>) -> ClipboardItem {
    let html = html.and_then(|bytes| match bytes.as_slice() {
        [0xFF, 0xFE, rest @ ..] => {
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).ok()
        }
        _ => String::from_utf8(bytes).ok(),
    });
    match html.filter(|html| !html.trim().is_empty()) {
        Some(html) => ClipboardItem::new_string_with_metadata(text, format!("{MARK}{html}")),
        None => ClipboardItem::new_string(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_rides_beside_the_text() {
        let item = with_html("hi".into(), Some(b"<b>hi</b>".to_vec()));
        assert_eq!(
            (item.text().as_deref(), html_of(&item)),
            (Some("hi"), Some("<b>hi</b>"))
        );
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("<i>x</i>".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(
            html_of(&with_html("x".into(), Some(utf16))),
            Some("<i>x</i>")
        );
        assert_eq!(html_of(&with_html("x".into(), None)), None);
    }
}

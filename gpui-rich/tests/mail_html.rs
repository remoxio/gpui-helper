use gpui_rich::model::codec::{DocumentCodec, EncodedDocument, HtmlCodec};

fn round_trip(html: &str) -> String {
    let codec = HtmlCodec::new(false);
    let document = codec
        .decode(&EncodedDocument::from_raw(html.to_owned()))
        .unwrap();
    codec.encode(&document).unwrap().as_str().to_owned()
}

#[test]
fn a_blocks_colour_and_font_reach_its_text() {
    let html = round_trip(
        r#"<p style="font-family:Georgia,serif;color:#336699;background:#eeeeee">Hi <b>you</b></p>"#,
    );
    assert!(
        html.contains("font-family:'Georgia'") && html.contains("color:#336699"),
        "{html}"
    );
    assert!(!html.contains("background"), "{html}");
}

#[test]
fn pictures_go_out_with_their_source() {
    let html = round_trip(
        r#"<p><img src="https://example.com/logo.png" alt="logo" width="120" height="40"></p>"#,
    );
    assert!(
        html.contains(r#"<img src="https://example.com/logo.png""#),
        "{html}"
    );
}

#[test]
fn layout_tables_stay_borderless_and_entities_decode() {
    let html = round_trip(
        r#"<table><tr><td>a &middot; b&mdash;c</td></tr></table><table border="1"><tr><td>d</td></tr></table>"#,
    );
    assert!(
        html.contains("<table><tbody>") && html.contains("a · b—c"),
        "{html}"
    );
    assert!(
        html.contains(r#"<table border="1" style="border-collapse:collapse">"#),
        "{html}"
    );
}

#[test]
fn empty_lines_keep_their_height_and_a_last_break_adds_none() {
    assert_eq!(
        round_trip("<p>a</p><p><br></p><p>b<br></p><p>c<br><br></p>"),
        "<p>a</p><p><br></p><p>b</p><p>c<br><br></p>"
    );
}

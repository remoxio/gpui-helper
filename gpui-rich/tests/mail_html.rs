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

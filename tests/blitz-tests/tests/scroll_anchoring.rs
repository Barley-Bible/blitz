//! Scroll anchoring: when content above what a scrolled box shows changes
//! size, the scroll offset follows, so the content in view stays put.

use blitz_dom::{DocumentConfig, ScrollBehavior, qual_name};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

fn doc() -> HtmlDocument {
    let items: String = (0..20)
        .map(|i| format!(r#"<div id="i{i}" style="height:100px"></div>"#))
        .collect();
    let mut doc = HtmlDocument::from_html(
        &format!(
            r#"<!doctype html><body style="margin:0"><div id="s" style="height:300px; overflow-y:scroll"><div id="list">{items}</div></div></body>"#
        ),
        DocumentConfig {
            viewport: Some(Viewport::new(800, 600, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve(0.0);
    doc
}

fn id(doc: &HtmlDocument, sel: &str) -> blitz_traits::node_id::NodeId {
    doc.query_selector(sel).unwrap().unwrap()
}

fn offset(doc: &HtmlDocument) -> f64 {
    doc.get_node(id(doc, "#s")).unwrap().scroll_offset().y
}

fn set_height(doc: &mut HtmlDocument, sel: &str, h: u32) {
    let n = id(doc, sel);
    doc.mutate()
        .set_attribute(n, qual_name!("style"), &format!("height:{h}px"));
    doc.resolve(0.0);
}

#[test]
fn content_growing_above_the_view_keeps_the_view_still() {
    let mut doc = doc();
    let s = id(&doc, "#s");
    doc.scroll_to(s, 0.0, 450.0, ScrollBehavior::Instant);
    set_height(&mut doc, "#i0", 400);
    assert_eq!(offset(&doc), 750.0);
}

#[test]
fn content_shrinking_or_removed_above_the_view_keeps_the_view_still() {
    let mut doc = doc();
    let s = id(&doc, "#s");
    doc.scroll_to(s, 0.0, 450.0, ScrollBehavior::Instant);
    set_height(&mut doc, "#i1", 40);
    assert_eq!(offset(&doc), 390.0);
    let gone = id(&doc, "#i0");
    doc.mutate().remove_and_drop_node(gone);
    doc.resolve(0.0);
    assert_eq!(offset(&doc), 290.0);
}

#[test]
fn content_changing_in_or_below_the_view_scrolls_nothing() {
    let mut doc = doc();
    let s = id(&doc, "#s");
    doc.scroll_to(s, 0.0, 450.0, ScrollBehavior::Instant);
    // #i4 straddles the top of the view: it is the anchor, and its own growth shows below
    set_height(&mut doc, "#i4", 300);
    set_height(&mut doc, "#i9", 500);
    assert_eq!(offset(&doc), 450.0);
}

#[test]
fn content_added_above_at_the_top_keeps_the_view_still() {
    // at offset 0 too (unlike some browsers): a reader that loads the
    // previous chapter while at the top keeps showing the same text
    let mut doc = doc();
    set_height(&mut doc, "#i0", 0);
    set_height(&mut doc, "#i0", 250);
    assert_eq!(offset(&doc), 250.0, "#i1 stays at the top");
}

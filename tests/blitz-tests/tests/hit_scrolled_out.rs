//! Content scrolled out of a scroll box is clipped, so it must not catch a
//! pointer over what is painted above or beside the box.

use blitz_dom::{DocumentConfig, ScrollBehavior};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

fn doc(header_style: &str) -> HtmlDocument {
    let items: String = (0..20)
        .map(|i| format!(r#"<div id="i{i}" style="height:100px"></div>"#))
        .collect();
    let mut doc = HtmlDocument::from_html(
        &format!(
            r#"<!doctype html><body style="margin:0"><div id="head" style="height:50px;{header_style}"></div><div id="s" style="height:300px; overflow-y:scroll">{items}</div><div id="foot" style="height:50px"></div></body>"#
        ),
        DocumentConfig {
            viewport: Some(Viewport::new(400, 600, 1.0, ColorScheme::Light)),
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

fn hit(doc: &HtmlDocument, x: f32, y: f32) -> Option<blitz_traits::node_id::NodeId> {
    doc.hit(x, y).map(|h| h.node_id)
}

#[test]
fn content_scrolled_out_of_a_box_does_not_catch_hits_above_or_below_it() {
    let mut doc = doc("");
    let s = id(&doc, "#s");
    doc.scroll_to(s, 0.0, 250.0, ScrollBehavior::Instant);
    doc.resolve(0.0);
    // the header, over where item 2 would be if it were not clipped
    assert_eq!(hit(&doc, 10.0, 25.0), Some(id(&doc, "#head")));
    // in the box: item 2 is at 200..300 of the content, shown from 50
    assert_eq!(hit(&doc, 10.0, 60.0), Some(id(&doc, "#i2")));
    // the footer, over item 5 below the box
    assert_eq!(hit(&doc, 10.0, 375.0), Some(id(&doc, "#foot")));
}

#[test]
fn a_positioned_header_is_still_hit_first() {
    let mut doc = doc("position:relative");
    let s = id(&doc, "#s");
    doc.scroll_to(s, 0.0, 250.0, ScrollBehavior::Instant);
    doc.resolve(0.0);
    assert_eq!(hit(&doc, 10.0, 25.0), Some(id(&doc, "#head")));
}

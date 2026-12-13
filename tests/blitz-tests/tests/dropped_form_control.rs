//! A form control (or `<style>`/`<title>`) added and then removed and dropped
//! within one mutation batch must not be processed when the batch is flushed:
//! its id no longer names a node. Dioxus does this when a popover with buttons
//! opens and closes before the next poll.

use blitz_dom::DocumentConfig;
use markup5ever::{LocalName, QualName, ns};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

fn make_doc(html: &str) -> HtmlDocument {
    let mut doc = HtmlDocument::from_html(
        html,
        DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve(0.0);
    doc
}

fn qual(tag: &str) -> QualName {
    QualName::new(None, ns!(html), LocalName::from(tag))
}

#[test]
fn elements_dropped_before_the_flush_are_skipped() {
    let mut doc = make_doc(r#"<!DOCTYPE html><html><body><form id="f"><div id="host"></div></form></body></html>"#);
    let host = doc.query_selector("#host").unwrap().unwrap();
    {
        let mut m = doc.mutate();
        for tag in ["button", "input", "style", "title"] {
            let el = m.create_element(qual(tag), vec![]);
            m.append_children(host, &[el]);
            m.remove_and_drop_node(el);
        }
        // and one that stays
        let kept = m.create_element(qual("button"), vec![]);
        m.append_children(host, &[kept]);
    } // the mutator flushes here
    doc.resolve(0.0);
    assert_eq!(doc.query_selector_all("button").unwrap().len(), 1);
}

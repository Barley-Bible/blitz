//! DOM and layout inspection helpers.

use std::fmt::Write as _;

use blitz_dom::{Document, Node, NodeData};
use blitz_traits::events::HitResult;
use blitz_traits::node_id::NodeId;

use crate::Harness;

/// An axis-aligned rectangle in page coordinates
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

impl<D: Document> Harness<D> {
    /// Find the first node matching `selector`.
    ///
    /// Panics if the selector fails to parse.
    pub fn query(&self, selector: &str) -> Option<NodeId> {
        self.base()
            .query_selector(selector)
            .expect("invalid selector")
    }

    /// Find the first node matching `selector`, panicking if there is no match
    pub fn node(&self, selector: &str) -> NodeId {
        self.query(selector)
            .unwrap_or_else(|| panic!("no node matching selector {selector:?}"))
    }

    /// All nodes matching `selector`
    pub fn query_all(&self, selector: &str) -> Vec<NodeId> {
        self.base()
            .query_selector_all(selector)
            .expect("invalid selector")
            .to_vec()
    }

    /// The border-box of the first element matching `selector`, in page coordinates
    pub fn layout_rect(&self, selector: &str) -> Rect {
        let node_id = self.node(selector);
        self.layout_rect_of(node_id)
    }

    /// The border-box of `node_id`, in page coordinates
    pub fn layout_rect_of(&self, node_id: NodeId) -> Rect {
        let doc = self.base();
        let node = doc.get_node(node_id).expect("node does not exist");
        let pos = node.absolute_position(0.0, 0.0);
        let layout = node.final_layout();
        Rect {
            x: pos.x,
            y: pos.y,
            width: layout.size.width,
            height: layout.size.height,
        }
    }

    /// Scroll each scroll container that holds the first element matching
    /// `selector`, innermost first, by just enough to bring the element into
    /// its visible box (its start edge, if it is larger than the box). Boxes
    /// showing the element's centre are left alone, as WebDriver's Element
    /// Click leaves an element whose in-view centre point it can find. The
    /// viewport is not scrolled.
    pub fn scroll_into_view(&mut self, selector: &str) {
        let node_id = self.node(selector);
        let mut from = node_id;
        loop {
            let step = {
                let doc = self.base();
                let mut next = doc.get_node(from).and_then(|n| n.containing_block());
                let mut found = None;
                while let Some(c) = next {
                    let node = doc.get_node(c).expect("node does not exist");
                    // the root element's scrolling is the viewport's
                    if node.is_scroll_container() && node.containing_block().is_some() {
                        found = Some(c);
                        break;
                    }
                    next = node.containing_block();
                }
                found.map(|c| {
                    let target = self.layout_rect_of(node_id);
                    let node = doc.get_node(c).unwrap();
                    let layout = node.final_layout();
                    let scroll = *node.scroll_offset();
                    // `layout_rect_of` takes a box's own scroll offset off its
                    // position; the box itself does not move when it scrolls
                    let outer = self.layout_rect_of(c);
                    let left = outer.x + scroll.x as f32 + layout.border.left;
                    let top = outer.y + scroll.y as f32 + layout.border.top;
                    let width = layout.size.width
                        - layout.border.left
                        - layout.border.right
                        - layout.scrollbar_size.width;
                    let height = layout.size.height
                        - layout.border.top
                        - layout.border.bottom
                        - layout.scrollbar_size.height;
                    // as WebDriver: only when its centre is out of the box
                    let delta = |start: f32, size: f32, view_start: f32, view_size: f32| {
                        let centre = start + size / 2.0;
                        if (view_start..=view_start + view_size).contains(&centre) {
                            0.0
                        } else if start < view_start || size > view_size {
                            start - view_start
                        } else if start + size > view_start + view_size {
                            start + size - (view_start + view_size)
                        } else {
                            0.0
                        }
                    };
                    let dx = delta(target.x, target.width, left, width);
                    let dy = delta(target.y, target.height, top, height);
                    (c, dx, dy)
                })
            };
            let Some((container, dx, dy)) = step else {
                break;
            };
            if dx != 0.0 || dy != 0.0 {
                self.base_mut().scroll_by(
                    container,
                    dx as f64,
                    dy as f64,
                    blitz_dom::ScrollBehavior::Instant,
                );
            }
            from = container;
        }
    }

    /// The center of the border-box of the first element matching `selector`,
    /// in page coordinates
    pub fn center_of(&self, selector: &str) -> (f32, f32) {
        self.layout_rect(selector).center()
    }

    /// The text content of the first element matching `selector`
    pub fn text_content(&self, selector: &str) -> String {
        let node_id = self.node(selector);
        let doc = self.base();
        doc.get_node(node_id).unwrap().text_content()
    }

    /// The value of attribute `attr` on the first element matching `selector`
    pub fn attr(&self, selector: &str, attr: &str) -> Option<String> {
        let node_id = self.node(selector);
        let doc = self.base();
        let node = doc.get_node(node_id).unwrap();
        let attrs = node.attrs()?;
        attrs
            .iter()
            .find(|a| *a.name.local == *attr)
            .map(|a| a.value.clone())
    }

    /// Hit-test page coordinates `(x, y)`
    pub fn hit(&self, x: f32, y: f32) -> Option<HitResult> {
        self.base().hit(x, y)
    }

    /// The node currently targeted by a hit-test at `(x, y)`, panicking on miss
    pub fn hit_node(&self, x: f32, y: f32) -> NodeId {
        self.hit(x, y)
            .unwrap_or_else(|| panic!("hit test at ({x}, {y}) did not land on a node"))
            .node_id
    }

    /// The currently focussed node, if any
    pub fn focused(&self) -> Option<NodeId> {
        self.base().get_focussed_node_id()
    }

    /// The currently hovered node, if any
    pub fn hovered(&self) -> Option<NodeId> {
        self.base().get_hover_node_id()
    }

    /// A stable text serialization of the DOM tree, including box geometry.
    ///
    /// Suitable for snapshot-style assertions and debugging. One node per line:
    ///
    /// ```text
    /// <div #main .container> @ (0,0) 800x600
    ///   "Some text" @ (0,0) 100x20
    /// ```
    pub fn dom_string(&self) -> String {
        let mut out = String::new();
        let doc = self.base();
        let root = doc.root_node();
        write_node(&mut out, &doc, root, 0);
        out
    }
}

fn write_node(out: &mut String, doc: &blitz_dom::BaseDocument, node: &Node, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }

    // Only elements (and anonymous blocks) have their own layout box
    let geometry = match &node.data {
        NodeData::Element(_) | NodeData::AnonymousBlock(_) => {
            let pos = node.absolute_position(0.0, 0.0);
            let layout = node.final_layout();
            format!(
                " @ ({},{}) {}x{}",
                pos.x, pos.y, layout.size.width, layout.size.height
            )
        }
        _ => String::new(),
    };

    match &node.data {
        NodeData::Document(_) => writeln!(out, "#document").unwrap(),
        NodeData::AnonymousBlock(_) => writeln!(out, "#anonymous{geometry}").unwrap(),
        NodeData::Text(data) => {
            let content = data.content.trim();
            if content.is_empty() {
                return;
            }
            writeln!(out, "{:?}", truncate(content, 60)).unwrap();
        }
        NodeData::Comment { contents } => {
            writeln!(out, "<!-- {:?} -->", truncate(contents.trim(), 60)).unwrap();
        }
        NodeData::Element(data) => {
            write!(out, "<{}", data.name.local).unwrap();
            if let Some(id) = node.attr(blitz_dom::local_name!("id")) {
                write!(out, " #{id}").unwrap();
            }
            if let Some(class) = node.attr(blitz_dom::local_name!("class")) {
                for class in class.split_ascii_whitespace() {
                    write!(out, " .{class}").unwrap();
                }
            }
            writeln!(out, ">{geometry}").unwrap();
        }
    }

    for child_id in node.children.iter() {
        if let Some(child) = doc.get_node(*child_id) {
            write_node(out, doc, child, depth + 1);
        }
    }
}

fn truncate(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

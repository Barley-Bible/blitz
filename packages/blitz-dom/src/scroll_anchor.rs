//! Scroll anchoring (after [CSS Scroll Anchoring], simplified): when a layout
//! moves what a scrolled box is showing, because content above it was
//! inserted, removed or resized, the box's scroll offset moves by the same
//! amount, so the content the user is looking at stays where it was.
//!
//! Before each layout, every box that scrolls vertically picks an anchor:
//! the first in-flow descendant box wholly in view, descending into boxes
//! that straddle an edge of the view (or the deepest such box). After the layout, the scroll
//! offset is shifted by how far the anchor moved within the box.
//!
//! Differences from the specification: there is no `overflow-anchor` opt-out
//! (Stylo supports it only in Gecko mode), anchoring also applies at a zero
//! scroll offset, nothing suppresses it (such as a change to the anchor's
//! own position style), and the viewport itself is not anchored.
//!
//! [CSS Scroll Anchoring]: https://drafts.csswg.org/css-scroll-anchoring/

use blitz_traits::node_id::NodeId;
use style::values::computed::Overflow;
use stylo_taffy::CopyStyleGetters;

use crate::BaseDocument;
use crate::scrolling::{ScrollAnimationState, ScrollTarget};
use crate::util::Point;

/// A scroll container's anchor and its distance from the container's top.
pub(crate) struct ScrollAnchor {
    scroller: NodeId,
    anchor: NodeId,
    top: f32,
}

impl BaseDocument {
    /// The anchor of every box that can scroll vertically (call before layout).
    pub(crate) fn select_scroll_anchors(&self) -> Vec<ScrollAnchor> {
        let root = self.try_root_element().map(|r| r.id);
        let mut anchors = vec![];
        for (id, node) in self.nodes.iter() {
            // cheap test first: nothing to scroll
            let Some(layout) = node.try_layout_data() else {
                continue;
            };
            if layout.final_layout.scroll_height() <= 0.0 || Some(id) == root {
                continue;
            }
            let scrolls = node
                .primary_styles()
                .is_some_and(|s| matches!(s.clone_overflow_y(), Overflow::Scroll | Overflow::Auto));
            if !scrolls {
                continue;
            }
            if let Some((anchor, top)) = self.find_anchor(id) {
                anchors.push(ScrollAnchor {
                    scroller: id,
                    anchor,
                    top,
                });
            }
        }
        anchors
    }

    /// The first in-flow box in view in `scroller`, and its distance from
    /// the scroller's top (not counting the scroll offset).
    fn find_anchor(&self, scroller: NodeId) -> Option<(NodeId, f32)> {
        let s = self.nodes.get(scroller)?;
        let view_top = s.scroll_offset().y as f32;
        let view_bottom = view_top + s.final_layout().size.height;
        let (mut parent, mut base) = (scroller, 0.0f32);
        loop {
            let children = self
                .nodes
                .get(parent)?
                .layout_children
                .borrow()
                .clone()
                .unwrap_or_default();
            let mut found = None;
            for &c in children.iter() {
                let Some(n) = self.nodes.get(c) else { continue };
                // out-of-flow boxes don't anchor (they are placed elsewhere)
                if n.containing_block() != Some(parent) {
                    continue;
                }
                let Some(l) = n.try_layout_data().map(|d| &d.final_layout) else {
                    continue;
                };
                let top = base + l.location.y;
                if l.size.height <= 0.0 || top + l.size.height <= view_top || top >= view_bottom {
                    continue;
                }
                found = Some((c, top, top + l.size.height));
                break;
            }
            let Some((c, top, bottom)) = found else {
                // nothing in view inside: the box itself (unless it is the scroller)
                return (parent != scroller).then_some((parent, base));
            };
            // a box wholly in view, or one we can't look inside; else look
            // inside it for one (a box straddling an edge of the view)
            let nested = self.nodes[c].primary_styles().is_some_and(|s| {
                !matches!(s.clone_overflow_y(), Overflow::Visible | Overflow::Clip)
            });
            if (top >= view_top && bottom <= view_bottom) || nested {
                return Some((c, top));
            }
            (parent, base) = (c, top);
        }
    }

    /// `anchor`'s distance from `scroller`'s top, if it is still inside it.
    fn anchor_top(&self, scroller: NodeId, anchor: NodeId) -> Option<f32> {
        let mut top = 0.0;
        let mut id = anchor;
        while id != scroller {
            let n = self.nodes.get(id)?;
            top += n.try_layout_data()?.final_layout.location.y;
            id = n.containing_block()?;
        }
        Some(top)
    }

    /// Shift each scroll offset by how far its anchor moved (call after layout).
    pub(crate) fn apply_scroll_anchors(&mut self, anchors: Vec<ScrollAnchor>) {
        for a in anchors {
            let Some(top) = self.anchor_top(a.scroller, a.anchor) else {
                continue;
            };
            let delta = (top - a.top) as f64;
            if delta.abs() < 0.01 {
                continue;
            }
            let (current, min, max) = self.scroll_state(ScrollTarget::Node(a.scroller), true);
            let y = (current.y + delta).clamp(min.y, max.y);
            if y != current.y {
                self.write_scroll_offset(ScrollTarget::Node(a.scroller), Point { x: current.x, y });
            }
            // a smooth scroll in progress keeps going to the same content
            if let ScrollAnimationState::ScrollTo(state) = &mut self.scroll_animation
                && state.target == ScrollTarget::Node(a.scroller)
            {
                state.start.y += delta;
                state.end.y += delta;
            }
        }
    }
}

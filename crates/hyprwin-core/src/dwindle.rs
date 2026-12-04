//! Arena-backed Dwindle Binary Space Partitioning (BSP) layout engine.
//!
//! All nodes live in a contiguous `Vec<Slot>` with a free list and an `O(1)`
//! `HashMap<WindowId, NodeId>` leaf index, avoiding recursive pointer chasing.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::geometry::{Insets, PhysicalRect};

/// Opaque platform-independent identifier for a managed window (`HWND` value on Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowId(pub u64);

/// Handle to a node inside a [`DwindleTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub usize);

/// Orientation along which an internal BSP node divides space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    /// Side-by-side (left / right).
    Horizontal,
    /// Stacked (top / bottom).
    Vertical,
}

impl SplitAxis {
    const fn toggle(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }

    const fn from_rect(rect: PhysicalRect) -> Self {
        if rect.width >= rect.height {
            Self::Horizontal
        } else {
            Self::Vertical
        }
    }
}

#[derive(Debug, Clone)]
enum NodeKind {
    Leaf(WindowId),
    Split {
        axis: SplitAxis,
        ratio: f32,
        left: NodeId,
        right: NodeId,
    },
}

#[derive(Debug, Clone)]
struct Node {
    parent: Option<NodeId>,
    kind: NodeKind,
}

#[derive(Debug, Clone)]
enum Slot {
    Occupied(Node),
    Free { next_free: Option<usize> },
}

/// Arena-backed Dwindle BSP tiling tree.
#[derive(Debug, Clone)]
pub struct DwindleTree {
    slots: Vec<Slot>,
    free_head: Option<usize>,
    leaf_index: HashMap<WindowId, NodeId>,
    root: Option<NodeId>,
    preserve_split: bool,
}

impl Default for DwindleTree {
    fn default() -> Self {
        Self::new(true)
    }
}

impl DwindleTree {
    /// Creates an empty Dwindle layout tree.
    pub fn new(preserve_split: bool) -> Self {
        Self {
            slots: Vec::new(),
            free_head: None,
            leaf_index: HashMap::new(),
            root: None,
            preserve_split,
        }
    }

    /// Number of tiled windows currently in the tree.
    pub fn len(&self) -> usize {
        self.leaf_index.len()
    }

    /// Returns `true` if no tiled windows are in the tree.
    pub fn is_empty(&self) -> bool {
        self.leaf_index.is_empty()
    }

    /// Returns `true` if `window` is currently tiled in this tree.
    pub fn contains(&self, window: WindowId) -> bool {
        self.leaf_index.contains_key(&window)
    }

    /// Inserts `window` into the tree, splitting either the currently focused `target`
    /// window (or the deepest trailing leaf when `target` is `None`).
    ///
    /// Returns `false` if `window` is already present in the tree.
    pub fn insert(
        &mut self,
        window: WindowId,
        target: Option<WindowId>,
        hint_rect: PhysicalRect,
    ) -> bool {
        if self.leaf_index.contains_key(&window) {
            return false;
        }

        let Some(root_id) = self.root else {
            let id = self.alloc_node(Node {
                parent: None,
                kind: NodeKind::Leaf(window),
            });
            self.root = Some(id);
            self.leaf_index.insert(window, id);
            return true;
        };

        let target_id = target
            .and_then(|w| self.leaf_index.get(&w).copied())
            .unwrap_or_else(|| self.trailing_leaf(root_id));

        let existing_window = match self.node(target_id).map(|n| &n.kind) {
            Some(NodeKind::Leaf(w)) => *w,
            _ => return false,
        };
        let parent_id = self.node(target_id).and_then(|n| n.parent);

        let target_rect = self
            .rect_for_node(target_id, hint_rect)
            .unwrap_or(hint_rect);
        let axis = SplitAxis::from_rect(target_rect);

        let left_id = self.alloc_node(Node {
            parent: Some(target_id),
            kind: NodeKind::Leaf(existing_window),
        });
        let right_id = self.alloc_node(Node {
            parent: Some(target_id),
            kind: NodeKind::Leaf(window),
        });

        if let Some(Slot::Occupied(node)) = self.slots.get_mut(target_id.0) {
            node.parent = parent_id;
            node.kind = NodeKind::Split {
                axis,
                ratio: 0.5,
                left: left_id,
                right: right_id,
            };
        }

        self.leaf_index.insert(existing_window, left_id);
        self.leaf_index.insert(window, right_id);
        true
    }

    /// Removes `window` from the tree, promoting its sibling node in-place.
    ///
    /// Returns `true` if the window existed and was removed.
    pub fn remove(&mut self, window: WindowId) -> bool {
        let Some(leaf_id) = self.leaf_index.remove(&window) else {
            return false;
        };

        let Some(parent_id) = self.node(leaf_id).and_then(|n| n.parent) else {
            self.free_node(leaf_id);
            self.root = None;
            return true;
        };

        let sibling_id = match self.node(parent_id).map(|n| &n.kind) {
            Some(NodeKind::Split { left, right, .. }) => {
                if *left == leaf_id {
                    *right
                } else {
                    *left
                }
            }
            _ => return false,
        };

        let grandparent_id = self.node(parent_id).and_then(|n| n.parent);
        let Some(sibling_node) = self.node(sibling_id).cloned() else {
            return false;
        };

        let new_kind = match sibling_node.kind {
            NodeKind::Leaf(w) => {
                self.leaf_index.insert(w, parent_id);
                NodeKind::Leaf(w)
            }
            NodeKind::Split {
                axis,
                ratio,
                left,
                right,
            } => {
                if let Some(Slot::Occupied(n)) = self.slots.get_mut(left.0) {
                    n.parent = Some(parent_id);
                }
                if let Some(Slot::Occupied(n)) = self.slots.get_mut(right.0) {
                    n.parent = Some(parent_id);
                }
                NodeKind::Split {
                    axis,
                    ratio,
                    left,
                    right,
                }
            }
        };

        if let Some(Slot::Occupied(parent_slot)) = self.slots.get_mut(parent_id.0) {
            parent_slot.parent = grandparent_id;
            parent_slot.kind = new_kind;
        }

        self.free_node(leaf_id);
        self.free_node(sibling_id);
        true
    }

    /// Toggles the split axis of `window`'s parent node (Dwindle `togglesplit`).
    pub fn toggle_split(&mut self, window: WindowId) -> bool {
        let Some(&leaf_id) = self.leaf_index.get(&window) else {
            return false;
        };
        let Some(parent_id) = self.node(leaf_id).and_then(|n| n.parent) else {
            return false;
        };
        let Some(Slot::Occupied(parent_node)) = self.slots.get_mut(parent_id.0) else {
            return false;
        };
        if let NodeKind::Split { axis, .. } = &mut parent_node.kind {
            *axis = axis.toggle();
            return true;
        }
        false
    }

    /// Adjusts the split ratio of `window`'s parent split, clamped to `[0.15, 0.85]`.
    pub fn set_parent_ratio(&mut self, window: WindowId, ratio: f32) -> bool {
        let Some(&leaf_id) = self.leaf_index.get(&window) else {
            return false;
        };
        let Some(parent_id) = self.node(leaf_id).and_then(|n| n.parent) else {
            return false;
        };
        let Some(Slot::Occupied(parent_node)) = self.slots.get_mut(parent_id.0) else {
            return false;
        };
        if let NodeKind::Split { ratio: r, .. } = &mut parent_node.kind {
            *r = ratio.clamp(0.15, 0.85);
            return true;
        }
        false
    }

    /// Computes final window rectangles into `out` without allocating if `out` has capacity.
    pub fn compute_layout_into(
        &self,
        work_area: PhysicalRect,
        gaps_in: u32,
        gaps_out: u32,
        out: &mut Vec<(WindowId, PhysicalRect)>,
    ) {
        out.clear();
        let Some(root_id) = self.root else {
            return;
        };
        let inner = work_area.inset(Insets::all(gaps_out));
        self.layout_node(root_id, inner, gaps_in, out);
    }

    /// Convenience helper returning all computed `(WindowId, PhysicalRect)` pairs.
    pub fn compute_layout(
        &self,
        work_area: PhysicalRect,
        gaps_in: u32,
        gaps_out: u32,
    ) -> Vec<(WindowId, PhysicalRect)> {
        let mut out = Vec::with_capacity(self.len());
        self.compute_layout_into(work_area, gaps_in, gaps_out, &mut out);
        out
    }

    fn layout_node(
        &self,
        node_id: NodeId,
        rect: PhysicalRect,
        gaps_in: u32,
        out: &mut Vec<(WindowId, PhysicalRect)>,
    ) {
        let Some(node) = self.node(node_id) else {
            return;
        };
        match &node.kind {
            NodeKind::Leaf(window) => out.push((*window, rect)),
            NodeKind::Split {
                axis,
                ratio,
                left,
                right,
            } => {
                let effective_axis = if self.preserve_split {
                    *axis
                } else {
                    SplitAxis::from_rect(rect)
                };
                let (left_rect, right_rect) = split_rect(rect, effective_axis, *ratio, gaps_in);
                self.layout_node(*left, left_rect, gaps_in, out);
                self.layout_node(*right, right_rect, gaps_in, out);
            }
        }
    }

    fn rect_for_node(&self, target: NodeId, root_rect: PhysicalRect) -> Option<PhysicalRect> {
        let root_id = self.root?;
        self.find_node_rect(root_id, target, root_rect)
    }

    fn find_node_rect(
        &self,
        cur: NodeId,
        target: NodeId,
        rect: PhysicalRect,
    ) -> Option<PhysicalRect> {
        if cur == target {
            return Some(rect);
        }
        let node = self.node(cur)?;
        match &node.kind {
            NodeKind::Leaf(_) => None,
            NodeKind::Split {
                axis,
                ratio,
                left,
                right,
            } => {
                let (l, r) = split_rect(rect, *axis, *ratio, 0);
                self.find_node_rect(*left, target, l)
                    .or_else(|| self.find_node_rect(*right, target, r))
            }
        }
    }

    fn trailing_leaf(&self, mut cur: NodeId) -> NodeId {
        while let Some(Node {
            kind: NodeKind::Split { right, .. },
            ..
        }) = self.node(cur)
        {
            cur = *right;
        }
        cur
    }

    fn node(&self, id: NodeId) -> Option<&Node> {
        match self.slots.get(id.0) {
            Some(Slot::Occupied(n)) => Some(n),
            _ => None,
        }
    }

    fn alloc_node(&mut self, node: Node) -> NodeId {
        if let Some(idx) = self.free_head {
            let next_free = match self.slots.get(idx) {
                Some(Slot::Free { next_free }) => *next_free,
                _ => None,
            };
            self.free_head = next_free;
            if let Some(slot) = self.slots.get_mut(idx) {
                *slot = Slot::Occupied(node);
            }
            return NodeId(idx);
        }
        let idx = self.slots.len();
        self.slots.push(Slot::Occupied(node));
        NodeId(idx)
    }

    fn free_node(&mut self, id: NodeId) {
        if let Some(slot) = self.slots.get_mut(id.0) {
            *slot = Slot::Free {
                next_free: self.free_head,
            };
            self.free_head = Some(id.0);
        }
    }
}

fn split_rect(
    rect: PhysicalRect,
    axis: SplitAxis,
    ratio: f32,
    gaps_in: u32,
) -> (PhysicalRect, PhysicalRect) {
    let clamped = ratio.clamp(0.15, 0.85);
    match axis {
        SplitAxis::Horizontal => {
            let usable = rect.width.saturating_sub(gaps_in);
            let left_w = scaled_u32(usable, clamped);
            let right_w = usable.saturating_sub(left_w);
            let left = PhysicalRect::new(rect.x, rect.y, left_w, rect.height);
            let right = PhysicalRect::new(
                rect.x
                    .saturating_add_unsigned(left_w.saturating_add(gaps_in)),
                rect.y,
                right_w,
                rect.height,
            );
            (left, right)
        }
        SplitAxis::Vertical => {
            let usable = rect.height.saturating_sub(gaps_in);
            let top_h = scaled_u32(usable, clamped);
            let bottom_h = usable.saturating_sub(top_h);
            let top = PhysicalRect::new(rect.x, rect.y, rect.width, top_h);
            let bottom = PhysicalRect::new(
                rect.x,
                rect.y
                    .saturating_add_unsigned(top_h.saturating_add(gaps_in)),
                rect.width,
                bottom_h,
            );
            (top, bottom)
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn scaled_u32(total: u32, ratio: f32) -> u32 {
    let value = (f64::from(total) * f64::from(ratio)).round();
    if value <= 0.0 {
        0
    } else if value >= f64::from(total) {
        total
    } else {
        value as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dwindle_inserts_splits_toggles_and_removes_cleanly() {
        let area = PhysicalRect::new(0, 0, 1920, 1080);
        let mut tree = DwindleTree::new(true);

        assert!(tree.insert(WindowId(1), None, area));
        assert!(tree.insert(WindowId(2), Some(WindowId(1)), area));
        assert!(tree.insert(WindowId(3), Some(WindowId(2)), area));
        assert_eq!(tree.len(), 3);

        let layout = tree.compute_layout(area, 4, 5);
        assert_eq!(layout.len(), 3);
        assert_eq!(layout[0], (WindowId(1), PhysicalRect::new(5, 5, 953, 1070)));
        assert_eq!(layout[1].0, WindowId(2));
        assert_eq!(layout[2].0, WindowId(3));
        assert_eq!(layout[1].1.x, layout[2].1.x);
        assert!(layout[1].1.y < layout[2].1.y);

        assert!(tree.toggle_split(WindowId(2)));
        let toggled = tree.compute_layout(area, 4, 5);
        assert_eq!(toggled[1].1.y, toggled[2].1.y);
        assert!(toggled[1].1.x < toggled[2].1.x);

        assert!(tree.remove(WindowId(2)));
        assert!(!tree.contains(WindowId(2)));
        assert_eq!(tree.len(), 2);

        assert!(tree.insert(WindowId(4), Some(WindowId(3)), area));
        assert_eq!(tree.len(), 3);
        assert!(tree.contains(WindowId(4)));
    }
}

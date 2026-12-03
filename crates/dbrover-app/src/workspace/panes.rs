//! The main area's panes (W21e, `docs/editor-ergonomics.md`): splitting the focused one, moving
//! a tab to the next, and focusing one by its number or, for Vim's `Ctrl-W`, by its direction. The explorer and the log console are not
//! panes of the main area, so none of this ever moves them or the focus to them.

use egui::Rect;
use egui_dock::{DockState, Node, NodeIndex, NodePath, Split, SurfaceIndex};

use super::{Tab, focus_tab, is_main_area_tab};
use crate::code_editor::PaneMove;

/// Which side of the focused pane a split puts the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    Right,
    Down,
}

impl SplitDirection {
    fn split(self) -> Split {
        match self {
            Self::Right => Split::Right,
            Self::Down => Split::Below,
        }
    }
}

/// A pane of the main area by its place in reading order, for View › Focus pane and ⌘1 to ⌘4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PaneNumber {
    One,
    Two,
    Three,
    Four,
}

impl PaneNumber {
    pub const ALL: [Self; 4] = [Self::One, Self::Two, Self::Three, Self::Four];

    /// Counting from 1, as the menu and the keys do.
    pub fn number(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
            Self::Four => 4,
        }
    }

    fn index(self) -> usize {
        self.number() - 1
    }
}

/// Half of the focused pane each, as VS Code splits.
const SPLIT_SHARE: f32 = 0.5;

/// The main area's panes, left to right and top to bottom: a split's left or upper side comes
/// before its right or lower side, all the way down. egui_dock keeps a split's left or upper
/// side in the left child, whichever way it was split, so this is the order on screen.
pub fn panes(layout: &DockState<Tab>) -> Vec<NodeIndex> {
    let nodes: Vec<&Node<Tab>> = layout.main_surface().iter().collect();
    let mut found = Vec::new();
    let mut to_visit = vec![NodeIndex::root()];
    while let Some(index) = to_visit.pop() {
        match nodes.get(index.0) {
            Some(Node::Leaf(leaf)) if leaf.tabs().iter().any(is_main_area_tab) => {
                found.push(index);
            }
            Some(Node::Vertical(_) | Node::Horizontal(_)) => {
                // Last in, first out: the left or upper side is visited first.
                to_visit.push(index.right());
                to_visit.push(index.left());
            }
            Some(Node::Leaf(_) | Node::Empty) | None => {}
        }
    }
    found
}

/// How many panes the main area has, for View › Focus pane.
pub fn pane_count(layout: &DockState<Tab>) -> usize {
    panes(layout).len()
}

/// Whether the focus is in one of the main area's panes, for Move tab to next pane.
pub fn has_focused_pane(layout: &DockState<Tab>) -> bool {
    focused_pane(layout).is_some()
}

/// The main area's pane that has the focus, if the focus is in the main area.
pub fn focused_pane(layout: &DockState<Tab>) -> Option<NodeIndex> {
    let focused = layout.focused_leaf()?;
    (focused.surface == SurfaceIndex::main() && panes(layout).contains(&focused.node))
        .then_some(focused.node)
}

/// Puts `tab` in a new pane beside the focused pane of the main area, or beside its first pane
/// when the focus is elsewhere, and focuses it. Returns `false`, changing nothing, when the
/// main area has no pane; the caller opens the tab the usual way then.
pub fn split(layout: &mut DockState<Tab>, direction: SplitDirection, tab: Tab) -> bool {
    let Some(pane) = focused_pane(layout).or_else(|| panes(layout).first().copied()) else {
        return false;
    };
    layout.main_surface_mut().split(
        pane,
        direction.split(),
        SPLIT_SHARE,
        Node::leaf(tab.clone()),
    );
    focus_tab(layout, &tab);
    true
}

/// Moves the focused tab of the main area to the next pane, the first after the last, and
/// focuses it there. With one pane, the tab gets a new pane to the right, unless it is the
/// pane's only tab. Returns whether a tab moved.
pub fn move_to_next_pane(layout: &mut DockState<Tab>) -> bool {
    let Some(pane) = focused_pane(layout) else {
        return false;
    };
    let tree = layout.main_surface();
    let Ok(leaf) = tree.leaf(pane) else {
        return false;
    };
    let Some(tab) = leaf.tabs().get(leaf.active.0).cloned() else {
        return false;
    };
    let tabs_in_pane = leaf.tabs().len();
    let panes = panes(layout);
    let next = panes
        .iter()
        .position(|found| *found == pane)
        .and_then(|at| panes.get((at + 1) % panes.len()))
        .copied()
        .filter(|next| *next != pane);
    match next {
        Some(next) => move_into(layout, tab, pane, next),
        None if tabs_in_pane > 1 => {
            remove(layout, &tab);
            split(layout, SplitDirection::Right, tab)
        }
        None => false,
    }
}

/// Moves `tab` from the pane `from` to the pane `to`, which holds other tabs.
fn move_into(layout: &mut DockState<Tab>, tab: Tab, from: NodeIndex, to: NodeIndex) -> bool {
    let tree = layout.main_surface();
    // Removing the last tab of `from` removes the pane, which renumbers others, so `to` is
    // found again afterwards by one of its tabs.
    let Some(beside) = tree
        .leaf(to)
        .ok()
        .and_then(|leaf| leaf.tabs().first().cloned())
    else {
        return false;
    };
    debug_assert_ne!(from, to, "the next pane is another pane");
    remove(layout, &tab);
    let Some((node, _)) = layout.main_surface().find_tab(&beside) else {
        return false;
    };
    layout.main_surface_mut()[node].append_tab(tab.clone());
    focus_tab(layout, &tab)
}

fn remove(layout: &mut DockState<Tab>, tab: &Tab) {
    if let Some(path) = layout.find_tab(tab) {
        layout.remove_tab(path);
    }
}

/// Focuses the main area's pane numbered `number` in reading order, if there is one.
pub fn focus_pane(layout: &mut DockState<Tab>, number: PaneNumber) -> bool {
    let Some(node) = panes(layout).get(number.index()).copied() else {
        return false;
    };
    focus_node(layout, node);
    true
}

fn focus_node(layout: &mut DockState<Tab>, node: NodeIndex) {
    layout.set_focused_node_and_surface(NodePath {
        surface: SurfaceIndex::main(),
        node,
    });
}

/// Vim's `Ctrl-W`: focuses the pane beside the focused one in `toward`'s direction, the
/// nearest where several are, or the next or previous in reading order, round from the last to
/// the first. Returns whether the focus moved.
pub fn focus_pane_toward(layout: &mut DockState<Tab>, toward: PaneMove) -> bool {
    let Some(focused) = focused_pane(layout) else {
        return false;
    };
    let panes = panes(layout);
    let Some(at) = panes.iter().position(|pane| *pane == focused) else {
        return false;
    };
    let count = panes.len();
    let target = match toward {
        PaneMove::Next => panes.get((at + 1) % count).copied(),
        PaneMove::Previous => panes.get((at + count - 1) % count).copied(),
        _ => beside(layout, &panes, focused, toward),
    };
    let Some(target) = target.filter(|target| *target != focused) else {
        return false;
    };
    focus_node(layout, target);
    true
}

/// The pane among `panes` nearest `from` in `toward`'s direction, among those it overlaps
/// across that direction, as drawn last frame.
fn beside(
    layout: &DockState<Tab>,
    panes: &[NodeIndex],
    from: NodeIndex,
    toward: PaneMove,
) -> Option<NodeIndex> {
    let tree = layout.main_surface();
    let from_rect = tree[from].rect()?;
    panes
        .iter()
        .filter_map(|pane| Some((*pane, tree[*pane].rect()?)))
        .filter_map(|(pane, rect)| Some((pane, distance(from_rect, rect, toward)?)))
        .min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(pane, _)| pane)
}

/// How far `to` is from `from` in `toward`'s direction, then how far off centre across it;
/// `None` when it isn't that way, or doesn't overlap `from` across it.
fn distance(from: Rect, to: Rect, toward: PaneMove) -> Option<(f32, f32)> {
    let across_x = || to.min.x < from.max.x && to.max.x > from.min.x;
    let across_y = || to.min.y < from.max.y && to.max.y > from.min.y;
    let (ahead, gap, overlaps, off_centre) = match toward {
        PaneMove::Left => (
            to.center().x < from.min.x,
            from.min.x - to.max.x,
            across_y(),
            to.center().y - from.center().y,
        ),
        PaneMove::Right => (
            to.center().x > from.max.x,
            to.min.x - from.max.x,
            across_y(),
            to.center().y - from.center().y,
        ),
        PaneMove::Up => (
            to.center().y < from.min.y,
            from.min.y - to.max.y,
            across_x(),
            to.center().x - from.center().x,
        ),
        PaneMove::Down => (
            to.center().y > from.max.y,
            to.min.y - from.max.y,
            across_x(),
            to.center().x - from.center().x,
        ),
        PaneMove::Next | PaneMove::Previous => return None,
    };
    (ahead && overlaps).then_some((gap, off_centre.abs()))
}

#[cfg(test)]
mod tests {
    use dbrover_core::DataSourceId;

    use super::super::default_layout;
    use super::*;

    /// `N` different tabs that live in the main area.
    fn tabs<const N: usize>() -> [Tab; N] {
        std::array::from_fn(|_| Tab::History(DataSourceId::generate()))
    }

    /// The tabs of each main-area pane, in reading order.
    fn pane_tabs(layout: &DockState<Tab>) -> Vec<Vec<Tab>> {
        panes(layout)
            .into_iter()
            .map(|pane| {
                layout.main_surface()[pane]
                    .tabs()
                    .unwrap_or_default()
                    .to_vec()
            })
            .collect()
    }

    fn focused_tab(layout: &mut DockState<Tab>) -> Option<Tab> {
        layout.find_active_focused().map(|(_, tab)| tab.clone())
    }

    #[test]
    fn splits_the_focused_pane_and_numbers_panes_in_reading_order() {
        let [one, two, three] = tabs();
        let mut layout = default_layout();
        assert_eq!(pane_tabs(&layout), [vec![Tab::Welcome]]);

        assert!(split(&mut layout, SplitDirection::Right, one.clone()));
        assert_eq!(focused_tab(&mut layout), Some(one.clone()));
        assert!(split(&mut layout, SplitDirection::Down, two.clone()));
        assert!(focus_pane(&mut layout, PaneNumber::One));
        assert!(split(&mut layout, SplitDirection::Down, three.clone()));
        assert_eq!(
            pane_tabs(&layout),
            [
                vec![Tab::Welcome],
                vec![three.clone()],
                vec![one.clone()],
                vec![two.clone()],
            ]
        );

        assert!(focus_pane(&mut layout, PaneNumber::Three));
        assert_eq!(focused_tab(&mut layout), Some(one.clone()));
        assert!(focus_pane(&mut layout, PaneNumber::Four));
        assert_eq!(focused_tab(&mut layout), Some(two.clone()));
        // The explorer and the log console are never panes of the main area.
        assert!(
            pane_tabs(&layout)
                .iter()
                .flatten()
                .all(|tab| !matches!(tab, Tab::Explorer | Tab::LogConsole))
        );
    }

    #[test]
    fn focusing_a_pane_that_isnt_there_changes_nothing() {
        let mut layout = default_layout();
        assert!(focus_pane(&mut layout, PaneNumber::One));
        assert!(!focus_pane(&mut layout, PaneNumber::Two));
        assert_eq!(focused_tab(&mut layout), Some(Tab::Welcome));
    }

    #[test]
    fn moves_the_focused_tab_to_the_next_pane_and_round() {
        let [one] = tabs();
        let mut layout = default_layout();
        workspace_open(&mut layout, one.clone());
        // One pane: the tab gets a new one to the right.
        assert!(move_to_next_pane(&mut layout));
        assert_eq!(pane_tabs(&layout), [vec![Tab::Welcome], vec![one.clone()]]);
        assert_eq!(focused_tab(&mut layout), Some(one.clone()));
        // The last pane's only tab goes round to the first, and its pane goes away.
        assert!(move_to_next_pane(&mut layout));
        assert_eq!(pane_tabs(&layout), [vec![Tab::Welcome, one.clone()]]);
        assert_eq!(focused_tab(&mut layout), Some(one.clone()));
    }

    #[test]
    fn a_pane_s_only_tab_has_nowhere_to_go() {
        let mut layout = default_layout();
        assert!(focus_pane(&mut layout, PaneNumber::One));
        assert!(!move_to_next_pane(&mut layout));
        assert_eq!(pane_tabs(&layout), [vec![Tab::Welcome]]);
    }

    #[test]
    fn nothing_splits_or_moves_while_the_focus_is_outside_the_main_area() {
        let [one] = tabs();
        let mut layout = default_layout();
        let explorer = layout
            .find_tab(&Tab::Explorer)
            .expect("the layout has the explorer");
        layout.set_focused_node_and_surface(explorer.node_path());
        assert!(!move_to_next_pane(&mut layout));
        // A split goes beside the first pane instead.
        assert!(split(&mut layout, SplitDirection::Right, one.clone()));
        assert_eq!(pane_tabs(&layout), [vec![Tab::Welcome], vec![one.clone()]]);
    }

    /// Lays the panes out as egui_dock would draw them: each split halves its rectangle.
    fn lay_out(layout: &mut DockState<Tab>) {
        let tree = layout.main_surface_mut();
        let mut to_visit = vec![(
            NodeIndex::root(),
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)),
        )];
        while let Some((index, rect)) = to_visit.pop() {
            let Some(node) = tree.iter_mut().nth(index.0) else {
                continue;
            };
            node.set_rect(rect);
            let (first, second) = match node {
                Node::Horizontal(_) => rect.split_left_right_at_fraction(0.5),
                Node::Vertical(_) => rect.split_top_bottom_at_fraction(0.5),
                Node::Leaf(_) | Node::Empty => continue,
            };
            to_visit.push((index.left(), first));
            to_visit.push((index.right(), second));
        }
    }

    #[test]
    fn ctrl_w_focuses_the_pane_that_way_or_the_next_one() {
        let [one, two] = tabs();
        let mut layout = default_layout();
        // Welcome on the left; `one` above `two` on the right.
        assert!(split(&mut layout, SplitDirection::Right, one.clone()));
        assert!(split(&mut layout, SplitDirection::Down, two.clone()));
        lay_out(&mut layout);

        let cases = [
            (PaneMove::Up, Some(one.clone())),
            (PaneMove::Up, None),
            (PaneMove::Left, Some(Tab::Welcome)),
            (PaneMove::Left, None),
            (PaneMove::Right, Some(one.clone())),
            (PaneMove::Down, Some(two.clone())),
            (PaneMove::Next, Some(Tab::Welcome)),
            (PaneMove::Previous, Some(two.clone())),
            (PaneMove::Previous, Some(one.clone())),
        ];
        for (toward, expected) in cases {
            let before = focused_tab(&mut layout);
            assert_eq!(
                focus_pane_toward(&mut layout, toward),
                expected.is_some(),
                "{toward:?}"
            );
            assert_eq!(focused_tab(&mut layout), expected.or(before), "{toward:?}");
        }
    }

    fn workspace_open(layout: &mut DockState<Tab>, tab: Tab) {
        super::super::open_in_main_area(layout, tab);
    }
}

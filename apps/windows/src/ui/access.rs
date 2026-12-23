//! What a screen reader learns of the window: the parts that `node.rs` says something about, in
//! the order they are drawn. The text fields are windows of their own and speak for themselves.

use super::canvas::Rect;
use super::node::{Act, Item, Layout, Role, Says};
use accesskit::{
    Action, ActionHandler, ActionRequest, ActivationHandler, HasPopup, Live, Node, NodeId, Toggled,
    TreeId, TreeInfo, TreeUpdate,
};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

const WINDOW: NodeId = NodeId(0);
/// An open sheet, around everything in it.
const SHEET: NodeId = NodeId(1);

/// Every part something is said about, each with the same number from one page to the next. A
/// part without an id is known by its words, and by how many before it have the same ones.
fn spoken(page: &Layout) -> impl Iterator<Item = (NodeId, &Item, &Says)> {
    let mut seen: HashMap<u64, u64> = HashMap::new();
    page.reachable().filter_map(move |item| {
        let says = item.says.as_ref()?;
        let name = if item.id.is_empty() {
            &says.name
        } else {
            &item.id
        };
        let mut hasher = DefaultHasher::new();
        (item.id.is_empty(), name).hash(&mut hasher);
        let before = seen.entry(hasher.finish()).or_default();
        before.hash(&mut hasher);
        *before += 1;
        Some((NodeId(hasher.finish().max(2)), item, says))
    })
}

/// Everything that can be reached now. `scale` is how many pixels of the screen one of ours is.
pub fn tree(page: &Layout, focus: Option<&str>, scale: f32) -> TreeUpdate {
    let mut nodes = Vec::new();
    let mut children = Vec::new();
    let mut focused = WINDOW;
    for (id, item, says) in spoken(page) {
        let mut node = Node::new(match says.role {
            Role::Title | Role::Heading => accesskit::Role::Heading,
            Role::Words => accesskit::Role::Label,
            Role::Button | Role::MenuButton => accesskit::Role::Button,
            Role::Tab => accesskit::Role::Tab,
            Role::Switch => accesskit::Role::Switch,
            Role::Choice => accesskit::Role::RadioButton,
            Role::Progress => accesskit::Role::ProgressIndicator,
        });
        match says.role {
            // The words of a label are its value.
            Role::Words => node.set_value(says.name.as_str()),
            Role::Title => {
                node.set_label(says.name.as_str());
                node.set_level(1);
            }
            Role::Heading => {
                node.set_label(says.name.as_str());
                node.set_level(2);
            }
            // A button has no value to a screen reader, so what is chosen goes into its name.
            Role::MenuButton if !says.value.is_empty() => {
                node.set_label(format!("{}, {}", says.name, says.value));
            }
            Role::Progress => {
                node.set_label(says.name.as_str());
                if let Ok(percent) = says.value.parse() {
                    node.set_numeric_value(percent);
                    node.set_min_numeric_value(0.0);
                    node.set_max_numeric_value(100.0);
                }
            }
            _ => node.set_label(says.name.as_str()),
        }
        if !says.help.is_empty() {
            node.set_description(says.help.as_str());
        }
        if let Some(on) = says.on {
            match says.role {
                Role::Tab => node.set_selected(on),
                Role::Switch | Role::Choice => node.set_toggled(Toggled::from(on)),
                _ => node.set_expanded(on),
            }
        }
        if let Some(act) = &item.act {
            if matches!(act, Act::Menu(_)) {
                node.set_has_popup(HasPopup::Menu);
            }
            if item.enabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        if says.at_once {
            node.set_live(Live::Polite);
        }
        node.add_action(Action::ScrollIntoView);
        if !item.enabled {
            node.set_disabled();
        }
        node.set_bounds(bounds(item.rect, scale));
        if focus.is_some_and(|focus| !item.id.is_empty() && item.id == focus) {
            focused = id;
        }
        children.push(id);
        nodes.push((id, node));
    }
    let mut window = Node::new(accesskit::Role::Window);
    window.set_label("Onset");
    if let Some(sheet) = page.reachable().next().filter(|item| item.modal) {
        let title = page.reachable().filter_map(|item| item.says.as_ref());
        let title = title
            .filter(|says| says.role == Role::Title)
            .map(|says| says.name.as_str());
        let mut node = Node::new(accesskit::Role::Dialog);
        node.set_label(title.collect::<String>());
        node.set_modal();
        node.set_bounds(bounds(sheet.rect, scale));
        node.set_children(std::mem::replace(&mut children, vec![SHEET]));
        nodes.push((SHEET, node));
    }
    window.set_children(children);
    nodes.push((WINDOW, window));
    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(WINDOW)),
        tree_id: TreeId::ROOT,
        focus: focused,
    }
}

fn bounds(rect: Rect, scale: f32) -> accesskit::Rect {
    let px = |v: f32| f64::from(v * scale);
    accesskit::Rect {
        x0: px(rect.x),
        y0: px(rect.y),
        x1: px(rect.right()),
        y1: px(rect.bottom()),
    }
}

/// The part a screen reader's request is about.
pub fn target<'a>(page: &'a Layout, request: &ActionRequest) -> Option<&'a Item> {
    spoken(page)
        .find(|(id, ..)| *id == request.target_node)
        .map(|(_, item, _)| item)
}

/// Gives the first tree.
pub struct FirstTree(pub Option<TreeUpdate>);

impl ActivationHandler for FirstTree {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.take()
    }
}

/// Hands each request to the window's own thread.
pub struct Requests<F>(pub F);

impl<F: Fn(ActionRequest)> ActionHandler for Requests<F> {
    fn do_action(&mut self, request: ActionRequest) {
        (self.0)(request);
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::Msg;
    use super::super::tests::{NOW, entry, shown, with_history};
    use super::*;

    // Failure modes covered:
    // 1. A part loses its number when the page above it changes, so Narrator loses its place.
    // 2. Two parts with the same words get one number.
    // 3. A request from Narrator goes to another part, or to one behind an open sheet.
    // 5. Narrator does not say that a sheet has opened, and what it is.
    // 4. The part with the focus is not the one Narrator is told about.

    fn number(page: &Layout, id: &str) -> NodeId {
        spoken(page)
            .find(|(_, item, _)| item.id == id)
            .map(|(number, ..)| number)
            .unwrap_or_else(|| panic!("{id} is not read out"))
    }

    fn click(number: NodeId) -> ActionRequest {
        ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: number,
            data: None,
        }
    }

    #[test]
    fn a_part_keeps_its_number_and_no_two_share_one() {
        let one = shown(&with_history(vec![entry(NOW, "same words")]));
        let two = shown(&with_history(vec![
            entry(NOW + 9, "same words"),
            entry(NOW, "same words"),
        ]));
        let row = format!("entry.id-{NOW}");
        assert_eq!(number(&one, &row), number(&two, &row));

        let mut numbers: Vec<_> = spoken(&two).map(|(number, ..)| number).collect();
        let count = numbers.len();
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), count);
    }

    #[test]
    fn a_request_reaches_its_part_and_none_behind_a_sheet() {
        let mut model = with_history(vec![entry(NOW, "Ask Dana")]);
        let page = shown(&model);
        let settings = click(number(&page, "page.Settings"));
        assert_eq!(target(&page, &settings).unwrap().id, "page.Settings");
        assert_eq!(
            tree(&page, Some("page.Settings"), 1.0).focus,
            settings.target_node
        );

        model.update(Msg::Fix(model.entries[0].id.clone()));
        let page = shown(&model);
        assert!(target(&page, &settings).is_none());
        let read = tree(&page, None, 1.0);
        assert_eq!(read.focus, WINDOW);
        let node = |id| &read.nodes.iter().find(|(it, _)| *it == id).unwrap().1;
        assert_eq!(node(WINDOW).children(), [SHEET]);
        assert_eq!(node(SHEET).label(), Some("Fix a word"));
        assert_eq!(node(SHEET).children().len(), read.nodes.len() - 2);
    }
}

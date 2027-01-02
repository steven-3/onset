//! What the window in front shows, for the names a dictation may be about. `screen_logic` has the
//! rules. The engine asks on a thread of its own, right after the key goes down.

use crate::windows::front_app::front_app_current;
use crate::windows::screen_logic::{About, Kind, MAX_PIECE, Node, may_read, read_outwards};
use crate::windows::uia::{self, Com};
use inflect_core::ScreenText;
use std::time::{Duration, Instant};
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// How much of the field is taken on each side of the cursor.
const BEFORE_CURSOR: usize = 600;
const AFTER_CURSOR: usize = 200;

pub fn read(budget: Duration) -> Option<ScreenText> {
    let deadline = Instant::now() + budget;
    let pid = uia::front_pid().filter(|&pid| pid != std::process::id())?;
    let app = front_app_current().ok().flatten().filter(may_read)?;
    let com = Com::start()?;
    let automation = uia::automation(&com)?;
    let focused = uia::focused_element(&automation)?;
    let (before_cursor, after_cursor) = around_cursor(&focused).unwrap_or_default();
    let tree = Tree::new(&automation)?;
    let pieces = read_outwards(Element::of(&tree, &focused)?, deadline);
    // The user can have gone to a password field or to another app meanwhile.
    if uia::front_pid() != Some(pid) || uia::focused_element(&automation).is_none() {
        return None;
    }
    Some(ScreenText {
        app_name: app.app_name,
        window_title: app.window_title,
        before_cursor,
        after_cursor,
        pieces,
    })
}

struct Tree {
    automation: IUIAutomation,
    walker: IUIAutomationTreeWalker,
    /// Brings what `About` needs along with each element, in one question.
    wanted: IUIAutomationCacheRequest,
    window: IUIAutomationElement,
    desktop: IUIAutomationElement,
}

impl Tree {
    fn new(automation: &IUIAutomation) -> Option<Self> {
        // SAFETY: Calls on live interfaces of this thread, here and below.
        unsafe {
            let wanted = automation.CreateCacheRequest().ok()?;
            for property in [
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_IsPasswordPropertyId,
                UIA_IsOffscreenPropertyId,
            ] {
                wanted.AddProperty(property).ok()?;
            }
            let hwnd = windows::Win32::Foundation::HWND(GetForegroundWindow());
            Some(Self {
                walker: automation.ControlViewWalker().ok()?,
                wanted,
                window: automation.ElementFromHandle(hwnd).ok()?,
                desktop: automation.GetRootElement().ok()?,
                automation: automation.clone(),
            })
        }
    }

    /// Whether they are the same. Also when the app does not say, so that the walk ends there.
    fn may_be(&self, a: &IUIAutomationElement, b: &IUIAutomationElement) -> bool {
        unsafe { self.automation.CompareElements(a, b) }.map_or(true, |same| same.as_bool())
    }
}

struct Element<'a> {
    tree: &'a Tree,
    element: IUIAutomationElement,
}

type Found = windows::core::Result<IUIAutomationElement>;

impl<'a> Element<'a> {
    fn of(tree: &'a Tree, element: &IUIAutomationElement) -> Option<Self> {
        let element = unsafe { element.BuildUpdatedCache(&tree.wanted) }.ok()?;
        Some(Self { tree, element })
    }

    fn found(&self, element: Found) -> Option<Self> {
        Some(Self {
            tree: self.tree,
            element: element.ok()?,
        })
    }
}

impl Node for Element<'_> {
    fn about(&self) -> Option<About> {
        let element = &self.element;
        unsafe {
            Some(About {
                kind: kind_of(element.CachedControlType().ok()?),
                name: element
                    .CachedName()
                    .map(|name| name.to_string())
                    .unwrap_or_default(),
                is_secret: element.CachedIsPassword().map_or(true, |is| is.as_bool()),
                is_hidden: element.CachedIsOffscreen().is_ok_and(|is| is.as_bool()),
            })
        }
    }

    fn parent(&self) -> Option<Self> {
        let Tree {
            walker,
            wanted,
            window,
            desktop,
            ..
        } = self.tree;
        if self.tree.may_be(&self.element, window) {
            return None;
        }
        let outer =
            self.found(unsafe { walker.GetParentElementBuildCache(&self.element, wanted) })?;
        // A list that opens from a field is a window of its own. Beside it are other apps.
        (!self.tree.may_be(&outer.element, desktop)).then_some(outer)
    }

    fn first_child(&self) -> Option<Self> {
        let Tree { walker, wanted, .. } = self.tree;
        self.found(unsafe { walker.GetFirstChildElementBuildCache(&self.element, wanted) })
    }

    fn last_child(&self) -> Option<Self> {
        let Tree { walker, wanted, .. } = self.tree;
        self.found(unsafe { walker.GetLastChildElementBuildCache(&self.element, wanted) })
    }

    fn next(&self) -> Option<Self> {
        let Tree { walker, wanted, .. } = self.tree;
        self.found(unsafe { walker.GetNextSiblingElementBuildCache(&self.element, wanted) })
    }

    fn previous(&self) -> Option<Self> {
        let Tree { walker, wanted, .. } = self.tree;
        self.found(unsafe { walker.GetPreviousSiblingElementBuildCache(&self.element, wanted) })
    }

    fn visible_text(&self) -> Option<String> {
        unsafe {
            let text: IUIAutomationTextPattern =
                self.element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
            let ranges = text.GetVisibleRanges().ok()?;
            let mut visible = String::new();
            // Some apps give one range for each line.
            for at in 0..ranges.Length().ok()?.min(100) {
                let room = MAX_PIECE.saturating_sub(visible.chars().count());
                if room == 0 {
                    break;
                }
                let line = ranges.GetElement(at).ok()?.GetText(room as i32).ok()?;
                visible.push_str(&line.to_string());
                visible.push('\n');
            }
            Some(visible)
        }
    }
}

fn kind_of(control: UIA_CONTROLTYPE_ID) -> Kind {
    [
        (UIA_TextControlTypeId, Kind::Text),
        (UIA_EditControlTypeId, Kind::Field),
        (UIA_DocumentControlTypeId, Kind::Document),
        (UIA_MenuBarControlTypeId, Kind::Never),
        (UIA_MenuControlTypeId, Kind::Never),
        (UIA_ScrollBarControlTypeId, Kind::Never),
        (UIA_SeparatorControlTypeId, Kind::Never),
        (UIA_ThumbControlTypeId, Kind::Never),
        (UIA_TitleBarControlTypeId, Kind::Never),
    ]
    .into_iter()
    .find(|(id, _)| *id == control)
    .map_or(Kind::Other, |(_, kind)| kind)
}

/// The text right before the cursor and right after it.
fn around_cursor(field: &IUIAutomationElement) -> Option<(String, String)> {
    unsafe {
        let text: IUIAutomationTextPattern = field.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let selected = text.GetSelection().ok()?;
        if selected.Length().ok()? != 1 {
            return None;
        }
        let selected = selected.GetElement(0).ok()?;
        let before = selected.Clone().ok()?;
        before
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                &selected,
                TextPatternRangeEndpoint_Start,
            )
            .ok()?;
        before
            .MoveEndpointByUnit(
                TextPatternRangeEndpoint_Start,
                TextUnit_Character,
                -(BEFORE_CURSOR as i32),
            )
            .ok()?;
        let after = selected.Clone().ok()?;
        after
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_Start,
                &selected,
                TextPatternRangeEndpoint_End,
            )
            .ok()?;
        after
            .MoveEndpointByUnit(
                TextPatternRangeEndpoint_End,
                TextUnit_Character,
                AFTER_CURSOR as i32,
            )
            .ok()?;
        // A text that is cut is cut at its end, and the end of this one is what matters. A
        // character can take several units.
        let before = before.GetText(-1).ok()?.to_string();
        let after = after.GetText(4 * AFTER_CURSOR as i32).ok()?.to_string();
        Some((before, after))
    }
}

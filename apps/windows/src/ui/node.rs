//! The tree a page is made of, and where each part of it goes.
//!
//! A page is a function from the model to one `Node`. It is made anew when the model changes, and
//! `lay_out` turns it into a flat list of places that is drawn, hit, read out and tested.

use super::canvas::{Ink, Measure, Picture, Rect, Type};
use super::icons::Icon;
use super::model::Msg;
use inflect_core::tokens::{layout, space};
use std::cell::Cell;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Len {
    /// As much as its content takes.
    Fit,
    /// As much as its content takes, or what the others leave of it.
    FitLast,
    /// This much, or what the others leave of it.
    UpTo(f32),
    /// What the others leave.
    Fill,
    Px(f32),
}

/// Wide enough for any words on one line.
const UNWRAPPED: f32 = 100_000.0;

/// The least that words on several lines, or on one that is cut, are given beside something else.
const LEAST_COLUMN: f32 = layout::PAGE_WIDTH / 4.0;
const LEAST_LINE: f32 = layout::PAGE_WIDTH / 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Across,
    Down,
    /// Each child over the one before it.
    Over,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Middle,
    /// At the right, in the middle of its height.
    Right,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pad {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// What is behind a part. `paint.rs` knows its colours in every state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paper {
    None,
    Rail,
    Page,
    Card,
    Sheet,
    /// Behind one word beside a name.
    Badge,
    /// How much of something is here, in percent. `None` while nobody knows.
    Progress(Option<u8>),
    /// Over the page behind a sheet.
    Scrim,
    Divider,
    /// The one main button of a view.
    Main,
    Other,
    Quiet,
    /// A row of a card that can be pressed, or that shows its buttons under the pointer.
    Row,
    /// A row of the sidebar.
    Nav {
        chosen: bool,
    },
    Track,
    Segment {
        chosen: bool,
    },
    Switch {
        on: bool,
    },
    Field,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Nothing,
    Words {
        words: String,
        role: Type,
        ink: Ink,
        lines: Option<u32>,
    },
    Icon(Icon, Ink),
    Picture(Picture),
    Field(Field),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Line,
    /// Several lines, where Enter starts a new one.
    Area,
    /// A line whose letters are not shown.
    Secret,
}

impl FieldKind {
    /// How many lines show at most. An area scrolls after that.
    pub const fn lines(self) -> u32 {
        match self {
            Self::Line | Self::Secret => 1,
            Self::Area => 12,
        }
    }
}

/// Text that can be edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub id: &'static str,
    /// What a screen reader calls it. The placeholder is gone once it has words.
    pub name: &'static str,
    pub value: String,
    pub placeholder: &'static str,
    pub kind: FieldKind,
}

impl Field {
    pub fn new(id: &'static str, name: &'static str, value: &str) -> Self {
        Self {
            id,
            name,
            value: value.to_owned(),
            placeholder: "",
            kind: FieldKind::Line,
        }
    }

    pub fn placeholder(mut self, placeholder: &'static str) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub fn kind(mut self, kind: FieldKind) -> Self {
        self.kind = kind;
        self
    }
}

/// One line of a menu that a button opens.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuLine {
    pub label: String,
    pub chosen: bool,
    /// `None` for a line that only says something.
    pub msg: Option<Msg>,
}

/// What pressing a part does.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Do(Msg),
    Menu(Vec<MenuLine>),
}

/// What a part is to a screen reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Title,
    Heading,
    Words,
    Button,
    Tab,
    Switch,
    Choice,
    MenuButton,
    Progress,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Says {
    pub role: Role,
    pub name: String,
    pub help: String,
    /// The value beside the name, such as what a menu button is set to.
    pub value: String,
    /// On, chosen or open, for a part that can be.
    pub on: Option<bool>,
    /// Read out as soon as it is there, wherever the person is.
    pub at_once: bool,
}

impl Says {
    pub fn new(role: Role, name: impl Into<String>) -> Self {
        Self {
            role,
            name: name.into(),
            help: String::new(),
            value: String::new(),
            on: None,
            at_once: false,
        }
    }

    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    pub fn at_once(mut self) -> Self {
        self.at_once = true;
        self
    }

    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = help.into();
        self
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    /// Names the part from one tree to the next. A setting's control has the setting's id.
    pub id: String,
    pub axis: Axis,
    /// How children sit across the axis.
    pub align: Align,
    pub width: Len,
    pub height: Len,
    pub min_height: f32,
    pub max_width: f32,
    pub pad: Pad,
    pub gap: f32,
    pub paper: Paper,
    pub content: Content,
    pub act: Option<Act>,
    pub enabled: bool,
    /// The menu of a right click.
    pub context: Vec<MenuLine>,
    pub says: Option<Says>,
    /// Its children move when they do not fit.
    pub scrolls: bool,
    /// Nothing outside it can be reached.
    pub modal: bool,
    /// Shows only while the pointer or the keyboard is at the row it is in. Over another part it
    /// takes no height of its own.
    pub shy: bool,
    /// Gives its place to a shy part while the pointer or the keyboard is at the row.
    pub yields: bool,
    /// Children that do not fit beside each other go on to a next line.
    pub wraps: bool,
    pub children: Vec<Node>,
    memo: Cell<Option<(f32, f32, f32)>>,
}

impl Node {
    pub fn new(axis: Axis) -> Self {
        Self {
            id: String::new(),
            axis,
            align: Align::Start,
            width: Len::Fit,
            height: Len::Fit,
            min_height: 0.0,
            max_width: f32::INFINITY,
            pad: Pad::default(),
            gap: 0.0,
            paper: Paper::None,
            content: Content::Nothing,
            act: None,
            enabled: true,
            context: Vec::new(),
            says: None,
            scrolls: false,
            modal: false,
            shy: false,
            yields: false,
            wraps: false,
            children: Vec::new(),
            memo: Cell::new(None),
        }
    }

    pub fn row(children: Vec<Node>) -> Self {
        let mut node = Self::new(Axis::Across).align(Align::Middle);
        node.children = children;
        node
    }

    pub fn column(children: Vec<Node>) -> Self {
        let mut node = Self::new(Axis::Down);
        node.children = children;
        node
    }

    pub fn over(children: Vec<Node>) -> Self {
        let mut node = Self::new(Axis::Over).align(Align::Middle);
        node.children = children;
        node
    }

    /// Takes room and draws nothing.
    pub fn space(width: Len, height: Len) -> Self {
        Self::new(Axis::Down).width(width).height(height)
    }

    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    pub fn width(mut self, width: Len) -> Self {
        self.width = width;
        self
    }

    pub fn height(mut self, height: Len) -> Self {
        self.height = height;
        self
    }

    pub fn fill(self) -> Self {
        self.width(Len::Fill)
    }

    pub fn min_height(mut self, height: f32) -> Self {
        self.min_height = height;
        self
    }

    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = width;
        self
    }

    pub fn pad(mut self, across: f32, down: f32) -> Self {
        self.pad = Pad {
            left: across,
            top: down,
            right: across,
            bottom: down,
        };
        self
    }

    pub fn pads(mut self, pad: Pad) -> Self {
        self.pad = pad;
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub fn paper(mut self, paper: Paper) -> Self {
        self.paper = paper;
        self
    }

    pub fn content(mut self, content: Content) -> Self {
        self.content = content;
        self
    }

    pub fn act(mut self, act: Act) -> Self {
        self.act = Some(act);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn context(mut self, context: Vec<MenuLine>) -> Self {
        self.context = context;
        self
    }

    pub fn says(mut self, says: Says) -> Self {
        self.says = Some(says);
        self
    }

    pub fn scrolls(mut self) -> Self {
        self.scrolls = true;
        self
    }

    pub fn modal(mut self) -> Self {
        self.modal = true;
        self
    }

    pub fn shy(mut self) -> Self {
        self.shy = true;
        self
    }

    pub fn yields(mut self) -> Self {
        self.yields = true;
        self
    }

    pub fn wraps(mut self) -> Self {
        self.wraps = true;
        self
    }

    /// The least width its words can be read in.
    fn least(&self, by: &mut dyn Measure) -> f32 {
        let inside = match &self.content {
            Content::Words {
                words, role, lines, ..
            } => {
                let whole = by.words(words, *role, UNWRAPPED, *lines).0;
                whole.min(if *lines == Some(1) {
                    LEAST_LINE
                } else {
                    LEAST_COLUMN
                })
            }
            _ => {
                let all: Vec<f32> = self.children.iter().map(|child| child.least(by)).collect();
                if self.axis == Axis::Across && !self.wraps {
                    all.iter().sum::<f32>() + self.gaps()
                } else {
                    all.into_iter().fold(0.0, f32::max)
                }
            }
        };
        match self.width {
            Len::Px(w) => w,
            Len::UpTo(w) => w / 2.0,
            Len::Fit | Len::FitLast | Len::Fill => inside + self.pad.left + self.pad.right,
        }
    }

    /// Whether its children need more than one line in this width.
    fn is_wrapped(&self, inside: f32, by: &mut dyn Measure) -> bool {
        self.wraps && {
            let needs: f32 = self.children.iter().map(|child| child.least(by)).sum();
            needs + self.gaps() > inside
        }
    }

    /// Where children of these sizes start when they go on to a next line, and how high they are
    /// together.
    fn flow(&self, sizes: &[(f32, f32)], inside: f32) -> (Vec<(f32, f32)>, f32) {
        let (mut x, mut y, mut line) = (0.0, 0.0, 0.0_f32);
        let mut places = Vec::with_capacity(sizes.len());
        for &(w, h) in sizes {
            if x > 0.0 && x + w > inside {
                (x, y, line) = (0.0, y + line + self.gap.min(space::SMALL), 0.0);
            }
            places.push((x, y));
            x += w + self.gap;
            line = line.max(h);
        }
        (places, y + line)
    }

    fn measure(&self, room: f32, by: &mut dyn Measure) -> (f32, f32) {
        if let Some((asked, w, h)) = self.memo.get()
            && asked == room
        {
            return (w, h);
        }
        let most = room.min(self.max_width);
        let outer = if let Len::Px(w) = self.width { w } else { most };
        let inside = (outer - self.pad.left - self.pad.right).max(0.0);
        let (w, h) = match &self.content {
            Content::Words {
                words, role, lines, ..
            } => by.words(words, *role, inside, *lines),
            Content::Nothing => self.measure_children(inside, by),
            Content::Field(field) => {
                let sizes_it = if field.kind == FieldKind::Area {
                    field.value.as_str()
                } else {
                    ""
                };
                by.words(sizes_it, Type::Help, inside, Some(field.kind.lines()))
            }
            Content::Icon(..) | Content::Picture(_) => (0.0, 0.0),
        };
        let w = match self.width {
            Len::Px(w) => w,
            Len::Fill => most,
            Len::UpTo(w) => w.min(most),
            Len::Fit | Len::FitLast => (w + self.pad.left + self.pad.right).min(most),
        };
        let h = match self.height {
            Len::Px(h) => h,
            _ => (h + self.pad.top + self.pad.bottom).max(self.min_height),
        };
        self.memo.set(Some((room, w, h)));
        (w, h)
    }

    fn gaps(&self) -> f32 {
        self.gap * self.children.len().saturating_sub(1) as f32
    }

    fn measure_children(&self, inside: f32, by: &mut dyn Measure) -> (f32, f32) {
        let wrapped = self.is_wrapped(inside, by);
        let sizes = self.child_sizes(wrapped, inside, by);
        if wrapped {
            return (inside, self.flow(&sizes, inside).1);
        }
        let across: Vec<f32> = sizes.iter().map(|size| size.0).collect();
        let down: Vec<f32> = sizes.iter().map(|size| size.1).collect();
        let most = |sizes: &[f32]| sizes.iter().copied().fold(0.0, f32::max);
        match self.axis {
            Axis::Across => (across.iter().sum::<f32>() + self.gaps(), most(&down)),
            Axis::Down => (most(&across), down.iter().sum::<f32>() + self.gaps()),
            Axis::Over => {
                let lasting = self.children.iter().zip(&down);
                let lasting = lasting.filter(|(child, _)| !child.shy);
                let down: Vec<f32> = lasting.map(|(_, h)| *h).collect();
                (most(&across), most(&down))
            }
        }
    }

    fn child_sizes(&self, wrapped: bool, inside: f32, by: &mut dyn Measure) -> Vec<(f32, f32)> {
        if wrapped || self.axis != Axis::Across {
            return self
                .children
                .iter()
                .map(|child| child.measure(inside, by))
                .collect();
        }
        let mut left = (inside - self.gaps()).max(0.0);
        let mut sizes = vec![(0.0, 0.0); self.children.len()];
        let fills = |child: &Node| child.width == Len::Fill;
        let gives_way = |child: &Node| matches!(child.width, Len::UpTo(_) | Len::FitLast);
        for later in [false, true] {
            for (child, size) in self.children.iter().zip(&mut sizes) {
                if !fills(child) && gives_way(child) == later {
                    *size = child.measure(left, by);
                    left = (left - size.0).max(0.0);
                }
            }
        }
        let share = left / self.children.iter().filter(|child| fills(child)).count() as f32;
        for (child, size) in self.children.iter().zip(&mut sizes) {
            if fills(child) {
                *size = child.measure(share, by);
            }
        }
        sizes
    }
}

/// A part in its place.
#[derive(Debug, Clone)]
pub struct Item {
    pub id: String,
    pub rect: Rect,
    /// The part of the window it may show in.
    pub clip: Rect,
    pub paper: Paper,
    pub content: Content,
    pub act: Option<Act>,
    /// Whether it and everything it is in can be used now.
    pub enabled: bool,
    /// Drawn paler, with everything in it, because it cannot be used.
    pub faded: bool,
    pub context: Vec<MenuLine>,
    pub says: Option<Says>,
    pub modal: bool,
    pub shy: bool,
    pub yields: bool,
    /// Whether this part is what clips the ones in it.
    pub clips: bool,
    /// Where the parts in it end in the list. They follow it.
    pub end: usize,
}

/// A part whose children move.
#[derive(Debug, Clone, PartialEq)]
pub struct Scroll {
    pub id: String,
    /// Its place in `Layout::items`.
    at: usize,
    pub rect: Rect,
    /// How high its children are together.
    pub content: f32,
    pub offset: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub items: Vec<Item>,
    pub scrolls: Vec<Scroll>,
}

pub fn lay_out(
    root: Node,
    width: f32,
    height: f32,
    offsets: &HashMap<String, f32>,
    by: &mut dyn Measure,
) -> Layout {
    let mut layout = Layout::default();
    let window = Rect::new(0.0, 0.0, width, height);
    layout.place(root, window, window, true, offsets, by);
    layout
}

impl Layout {
    fn place(
        &mut self,
        mut node: Node,
        rect: Rect,
        clip: Rect,
        enabled: bool,
        offsets: &HashMap<String, f32>,
        by: &mut dyn Measure,
    ) {
        let children = std::mem::take(&mut node.children);
        let at = self.items.len();
        let faded = enabled && !node.enabled;
        let enabled = enabled && node.enabled;
        self.items.push(Item {
            id: node.id.clone(),
            rect,
            clip,
            paper: node.paper,
            content: std::mem::replace(&mut node.content, Content::Nothing),
            act: node.act.take(),
            enabled,
            faded,
            context: std::mem::take(&mut node.context),
            says: node.says.take(),
            modal: node.modal,
            shy: node.shy,
            yields: node.yields,
            clips: node.scrolls,
            end: 0,
        });
        let inside = Rect::new(
            rect.x + node.pad.left,
            rect.y + node.pad.top,
            (rect.w - node.pad.left - node.pad.right).max(0.0),
            (rect.h - node.pad.top - node.pad.bottom).max(0.0),
        );
        node.children = children;
        let wrapped = node.is_wrapped(inside.w, by);
        let sizes = node.child_sizes(wrapped, inside.w, by);
        let flowing = wrapped.then(|| node.flow(&sizes, inside.w).0);
        let gaps = node.gaps();
        let children = std::mem::take(&mut node.children);

        let (mut x, mut y) = (inside.x, inside.y);
        let mut clip = clip;
        let used: f32 = sizes.iter().map(|size| size.1).sum::<f32>() + gaps;
        if node.scrolls {
            let content = used + node.pad.top + node.pad.bottom;
            let furthest = (content - rect.h).max(0.0);
            let offset = offsets
                .get(&node.id)
                .copied()
                .unwrap_or_default()
                .clamp(0.0, furthest);
            self.scrolls.push(Scroll {
                id: node.id.clone(),
                at,
                rect,
                content,
                offset,
            });
            y -= offset;
            clip = clip.within(rect);
        }
        let growing = children
            .iter()
            .filter(|child| child.height == Len::Fill)
            .count();
        // What a child that fills the height gets: what the others leave.
        let share = if growing == 0 {
            0.0
        } else {
            let fixed: f32 = children
                .iter()
                .zip(&sizes)
                .filter(|(child, _)| child.height != Len::Fill)
                .map(|(_, size)| size.1)
                .sum();
            ((inside.h - gaps - fixed) / growing as f32).max(0.0)
        };
        let middle = |room: f32, size: f32| match node.align {
            Align::Start => 0.0,
            Align::Middle | Align::Right => ((room - size) / 2.0).max(0.0),
        };
        for (at, (child, (w, h))) in children.into_iter().zip(sizes).enumerate() {
            let grows = child.height == Len::Fill;
            let place = match node.axis {
                Axis::Across if let Some(places) = &flowing => {
                    let (x, y) = places[at];
                    Rect::new(inside.x + x, inside.y + y, w, h)
                }
                Axis::Across => {
                    let h = if grows { inside.h } else { h };
                    let place = Rect::new(x, y + middle(inside.h, h), w, h);
                    x += w + node.gap;
                    place
                }
                Axis::Down => {
                    let h = if grows { share } else { h };
                    let place = Rect::new(x + middle(inside.w, w), y, w, h);
                    y += h + node.gap;
                    place
                }
                Axis::Over => {
                    let h = match grows {
                        true => inside.h,
                        false if child.shy => h,
                        false => h.min(inside.h),
                    };
                    let aside = if node.align == Align::Right {
                        inside.w - w
                    } else {
                        middle(inside.w, w)
                    };
                    let down = if child.shy {
                        (inside.h - h) / 2.0
                    } else {
                        middle(inside.h, h)
                    };
                    Rect::new(x + aside, y + down, w, h)
                }
            };
            self.place(child, place, clip, enabled, offsets, by);
        }
        self.items[at].end = self.items.len();
    }

    /// The parts that can be reached now: those of the sheet when one is open.
    fn reach(&self) -> std::ops::Range<usize> {
        self.items
            .iter()
            .rposition(|item| item.modal)
            .map_or(0..self.items.len(), |at| at..self.items[at].end)
    }

    pub fn reachable(&self) -> impl DoubleEndedIterator<Item = &Item> {
        self.items[self.reach()].iter()
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|item| !id.is_empty() && item.id == id)
    }

    /// The topmost part at a point that does something when it is pressed.
    pub fn hit(&self, x: f32, y: f32) -> Option<&Item> {
        self.reachable().rev().find(|item| {
            item.act.is_some() && item.enabled && item.rect.has(x, y) && item.clip.has(x, y)
        })
    }

    /// What lights up at a point: the part that `hit` finds, and the row it is in. A row need
    /// not do anything itself.
    pub fn under(&self, x: f32, y: f32) -> impl Iterator<Item = &Item> {
        self.reachable().filter(move |item| {
            (item.act.is_some() || item.paper == Paper::Row)
                && item.enabled
                && item.rect.has(x, y)
                && item.clip.has(x, y)
        })
    }

    /// The menu of a right click at a point.
    pub fn context_at(&self, x: f32, y: f32) -> &[MenuLine] {
        self.reachable()
            .rev()
            .find(|item| !item.context.is_empty() && item.rect.has(x, y) && item.clip.has(x, y))
            .map_or(&[], |item| &item.context)
    }

    /// What the wheel scrolls at a point.
    pub fn scroll_at(&self, x: f32, y: f32) -> Option<&Scroll> {
        let reach = self.reach();
        self.scrolls
            .iter()
            .rfind(|area| reach.contains(&area.at) && area.rect.has(x, y))
    }

    /// The next part Tab goes to from `from`, or the one before it.
    pub fn next_focus(&self, from: Option<&str>, back: bool) -> Option<&Item> {
        let stops: Vec<&Item> = self
            .reachable()
            .filter(|item| {
                item.enabled && (item.act.is_some() || matches!(item.content, Content::Field(_)))
            })
            .collect();
        let count = stops.len();
        if count == 0 {
            return None;
        }
        let now = from.and_then(|id| stops.iter().position(|item| item.id == id));
        let next = match (now, back) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
        };
        Some(stops[next])
    }
}

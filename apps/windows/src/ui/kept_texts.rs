//! Which set texts are kept from one layout to the next. No Windows calls, so that every system
//! tests it.
//!
//! Laying out a page asks for the size of every text on it, also of the rows that do not show. So
//! a page needs all its sizes at once, however long it is. Only what is drawn needs the text
//! itself, set in its font, which is far bigger than its size.

use super::canvas::Type;
use std::collections::HashMap;
use std::hash::Hash;

/// How many sizes are kept, and how many set texts, before the ones not used last are forgotten.
const MOST: usize = 2000;

/// All that the look of a text depends on, next to the text size of Windows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TextKey {
    words: String,
    role: Type,
    width: u32,
    lines: Option<u32>,
}

impl TextKey {
    pub fn new(words: &str, role: Type, width: f32, lines: Option<u32>) -> Self {
        Self {
            words: words.to_owned(),
            role,
            width: width.to_bits(),
            lines,
        }
    }
}

/// `T` is a text set in its font.
pub struct KeptTexts<T> {
    sizes: Kept<(f32, f32)>,
    texts: Kept<T>,
}

impl<T: Clone> KeptTexts<T> {
    pub fn new() -> Self {
        Self {
            sizes: Kept::new(),
            texts: Kept::new(),
        }
    }

    pub fn size(&mut self, key: &TextKey) -> Option<(f32, f32)> {
        self.sizes.get(key)
    }

    pub fn text(&mut self, key: &TextKey) -> Option<T> {
        self.texts.get(key)
    }

    /// After a text was set to learn its size. It is often drawn next, so it is kept too while
    /// there is room.
    pub fn measured(&mut self, key: TextKey, size: (f32, f32), text: T) {
        if self.texts.all.len() < MOST {
            self.texts.put(key.clone(), text);
        }
        self.sizes.put(key, size);
    }

    /// After a text was set to draw it.
    pub fn drawn(&mut self, key: TextKey, text: T) {
        self.texts.put(key, text);
    }

    /// A page was laid out: it asked for every size it needs.
    pub fn end_layout(&mut self) {
        self.sizes.end_turn();
    }

    /// A page was drawn: it asked for every text that shows.
    pub fn end_frame(&mut self) {
        self.texts.end_turn();
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }
}

struct Kept<V> {
    /// Each with the turn it was last used in.
    all: HashMap<TextKey, (V, u64)>,
    turn: u64,
    /// How many were used in this turn.
    used: usize,
}

impl<V: Clone> Kept<V> {
    fn new() -> Self {
        Self {
            all: HashMap::new(),
            turn: 0,
            used: 0,
        }
    }

    fn get(&mut self, key: &TextKey) -> Option<V> {
        let (value, last) = self.all.get_mut(key)?;
        if *last != self.turn {
            *last = self.turn;
            self.used += 1;
        }
        Some(value.clone())
    }

    fn put(&mut self, key: TextKey, value: V) {
        let before = self.all.insert(key, (value, self.turn));
        if before.is_none_or(|(_, last)| last != self.turn) {
            self.used += 1;
        }
    }

    /// Forgets what this turn did not use once there is too much of it. What the turn did use
    /// stays, however much that is. At least half goes each time, so that looking through all of
    /// them is rare.
    fn end_turn(&mut self) {
        if self.all.len() > MOST.max(2 * self.used) {
            let turn = self.turn;
            self.all.retain(|_, (_, last)| *last == turn);
            self.all.shrink_to(MOST);
        }
        self.turn += 1;
        self.used = 0;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::canvas::{Canvas, Color, Measure, Picture, Rect};
    use super::super::icons::Icon;
    use super::super::model::{Model, Msg, PAGE_SCROLL, Page};
    use super::super::node::{Layout, lay_out};
    use super::super::paint::{Still, paint};
    use super::super::tests::{NOW, Utc, entry, with_history};
    use super::super::view;
    use super::super::vocabulary::WORD_SEARCH_FIELD;
    use super::*;
    use inflect_core::{VocabEntry, VocabId, VocabSource};

    // Failure modes covered:
    // 1. A page that needs more texts than are kept sets them all again at each notch of the wheel.
    // 2. Texts of an older width, search or page are kept for ever.
    // 3. A text comes back in another width, role or number of lines than it was asked for in.

    /// What a mouse wheel moves by at Windows' usual three lines, and more than a row.
    const NOTCH: f32 = 120.0;
    /// More than a page asks for beside its rows: the sidebar, the title, the buttons.
    const AROUND: usize = 60;

    pub fn vocabulary(count: usize) -> Model {
        let mut model = with_history(Vec::new());
        model.page = Page::Vocabulary;
        model.words = (0..count)
            .map(|at| VocabEntry {
                id: VocabId::new(format!("w{at}")),
                term: format!("Term {at}"),
                heard_as: (0..at % 3).map(|by| format!("turn {at} {by}")).collect(),
                source: [VocabSource::Learned, VocabSource::Manual][at % 2],
                enabled: true,
                hits: 0,
                in_names: Vec::new(),
            })
            .collect();
        model
    }

    fn history(count: usize) -> Model {
        let said = |at| format!("{at} please move the launch checklist into the shared folder");
        let entries = (0..count as u64).map(|at| entry(NOW - at * 3_600_000, &said(at)));
        with_history(entries.collect())
    }

    /// Lays out and draws a page the way `window.rs` does, `scrolled` down.
    pub fn show<C: Canvas>(
        model: &Model,
        width: f32,
        scrolled: f32,
        on: &mut C,
        end_layout: fn(&mut C),
    ) -> Layout {
        let offsets = HashMap::from([(PAGE_SCROLL.to_owned(), scrolled)]);
        let page = lay_out(view(model, &Utc), width, 668.0, &offsets, on);
        end_layout(on);
        paint(&page, false, &Still, on);
        page
    }

    /// Uses what is kept as `direct2d.rs` does. A set text is what it was asked for.
    struct Window {
        kept: KeptTexts<TextKey>,
        set: usize,
        width: f32,
    }

    impl Window {
        fn new() -> Self {
            Self {
                kept: KeptTexts::new(),
                set: 0,
                width: 1040.0,
            }
        }

        /// How many texts are set to show the page.
        fn show(&mut self, model: &Model, scrolled: f32) -> usize {
            self.set = 0;
            show(model, self.width, scrolled, self, |it| it.kept.end_layout());
            self.kept.end_frame();
            assert!(self.texts() <= MOST + 200, "{} set texts", self.texts());
            self.set
        }

        /// How many texts are set to go down by `notches` and up again.
        fn scroll(&mut self, model: &Model, notches: usize) -> usize {
            let down = 0..=notches;
            down.clone()
                .chain(down.rev())
                .map(|at| self.show(model, at as f32 * NOTCH))
                .sum()
        }

        fn sizes(&self) -> usize {
            self.kept.sizes.all.len()
        }

        fn texts(&self) -> usize {
            self.kept.texts.all.len()
        }
    }

    impl Measure for Window {
        fn words(&mut self, words: &str, role: Type, width: f32, lines: Option<u32>) -> (f32, f32) {
            let key = TextKey::new(words, role, width, lines);
            let whole = words.chars().count() as f32 * 7.0;
            let on = (whole / width).ceil().max(1.0);
            let on = lines.map_or(on, |most| on.min(most as f32));
            let size = (whole.min(width), on * role.line());
            if let Some(kept) = self.kept.size(&key) {
                assert_eq!(kept, size, "{key:?}");
                return kept;
            }
            self.set += 1;
            self.kept.measured(key.clone(), size, key);
            size
        }
    }

    impl Canvas for Window {
        fn scale(&self) -> f32 {
            1.0
        }

        fn write(&mut self, rect: Rect, words: &str, role: Type, lines: Option<u32>, _: Color) {
            let key = TextKey::new(words, role, rect.w, lines);
            if let Some(kept) = self.kept.text(&key) {
                assert_eq!(kept, key);
                return;
            }
            self.set += 1;
            self.kept.drawn(key.clone(), key);
        }

        fn field(&mut self, rect: Rect, words: &str, lines: Option<u32>, color: Color) {
            self.write(rect, words, Type::Help, lines, color);
        }

        fn fill(&mut self, _: Rect, _: f32, _: Color) {}
        fn edge(&mut self, _: Rect, _: f32, _: f32, _: Color) {}
        fn icon(&mut self, _: Rect, _: Icon, _: Color) {}
        fn picture(&mut self, _: Rect, _: &Picture, _: f32) {}
        fn clip(&mut self, _: Rect) {}
        fn unclip(&mut self) {}
        fn shrink(&mut self, _: Rect, _: f32) {}
        fn unshrink(&mut self) {}
    }

    /// Scrolls where the page was never drawn, then where it was.
    fn scrolls_without_setting_texts(model: &Model, what: &str) {
        let mut window = Window::new();
        window.show(model, 0.0);
        let notches = 2;
        let new = window.scroll(model, notches);
        // Only what comes into view, about four rows of three texts at a notch.
        assert!(new <= notches * 16, "{what}: {new} new");
        assert_eq!(window.scroll(model, notches), 0, "{what}");
    }

    #[test]
    fn a_notch_of_the_wheel_sets_no_text_again() {
        for count in [100, 500, 600, 1000, 5000] {
            scrolls_without_setting_texts(&vocabulary(count), &format!("{count} words"));
        }
        for count in [50, 1000, 3000] {
            scrolls_without_setting_texts(&history(count), &format!("{count} dictations"));
        }
    }

    #[test]
    fn from_one_end_of_a_long_page_to_the_other_only_new_rows_are_set() {
        let model = vocabulary(1000);
        let mut window = Window::new();
        window.show(&model, 0.0);
        for at in (0..12).chain((0..12).rev()) {
            let set = window.show(&model, at as f32 * 5000.0);
            assert!(set <= AROUND, "{set} at {at}");
        }
    }

    #[test]
    fn older_widths_are_forgotten() {
        let model = vocabulary(1000);
        let mut window = Window::new();
        window.show(&model, 0.0);
        let needed = window.sizes();
        for step in 1..=7 {
            window.width = 1040.0 - 4.0 * step as f32;
            let set = window.show(&model, 0.0);
            assert!(set <= needed + AROUND, "{set} set, {needed} needed");
            assert!(window.sizes() <= 3 * needed, "{} sizes", window.sizes());
        }
        window.show(&model, 0.0);
        assert_eq!(window.show(&model, 0.0), 0);
    }

    #[test]
    fn a_new_text_size_sets_the_page_once() {
        let model = vocabulary(1000);
        let mut window = Window::new();
        let first = window.show(&model, 0.0);
        // As `Direct2d::resize` does.
        window.kept.clear();
        assert_eq!((window.sizes(), window.texts()), (0, 0));
        assert_eq!(window.show(&model, 0.0), first);
        assert_eq!(window.show(&model, 0.0), 0);
    }

    #[test]
    fn a_search_sets_at_most_what_it_brings_back() {
        let mut model = vocabulary(1000);
        let mut window = Window::new();
        let whole = window.show(&model, 0.0);
        for typed in ["t", "te", "term", "term 1", "term 10", "term 100"] {
            model.update(Msg::Typed(WORD_SEARCH_FIELD, typed.to_owned()));
            let set = window.show(&model, 0.0);
            assert!(set <= AROUND, "{set} for {typed}");
        }
        // Only a few words are left, and what the others needed has gone.
        assert!(window.sizes() <= MOST, "{} sizes", window.sizes());
        model.update(Msg::Typed(WORD_SEARCH_FIELD, String::new()));
        assert!(window.show(&model, 0.0) <= whole);
        assert_eq!(window.show(&model, 0.0), 0);
    }

    #[test]
    fn a_long_page_is_forgotten_once_it_is_left() {
        let mut model = vocabulary(1500);
        let mut window = Window::new();
        let mut held = Vec::new();
        for _ in 0..4 {
            model.page = Page::Vocabulary;
            window.show(&model, 0.0);
            assert!(window.sizes() > 2 * MOST);
            assert_eq!(window.show(&model, 0.0), 0);
            model.page = Page::Settings;
            window.show(&model, 0.0);
            assert!(window.sizes() <= MOST, "{} sizes", window.sizes());
            held.push((window.sizes(), window.texts()));
        }
        assert_eq!(held[1], held[3], "more is held each time");
    }
}

//! Draws a page. Every colour a part has, in every state, is here.

use super::canvas::{Canvas, Color, Ink, Rect};
use super::node::{Content, FieldKind, Item, Layout, Paper};
use inflect_core::tokens::{colors, layout, motion, radius, space};

/// What moves or lights up. Each is between 0 and 1.
pub trait Live {
    fn hover(&self, id: &str) -> f32;
    fn press(&self, id: &str) -> f32;
    /// How far a switch is on its way to `on`.
    fn on(&self, id: &str, on: bool) -> f32;
    /// Whether the focus ring is around this part.
    fn focus(&self, id: &str) -> bool;
}

/// Nothing is under the pointer and nothing moves.
pub struct Still;

impl Live for Still {
    fn hover(&self, _: &str) -> f32 {
        0.0
    }

    fn press(&self, _: &str) -> f32 {
        0.0
    }

    fn on(&self, _: &str, on: bool) -> f32 {
        f32::from(on)
    }

    fn focus(&self, _: &str) -> bool {
        false
    }
}

pub fn paint(page: &Layout, dark: bool, live: &dyn Live, on: &mut dyn Canvas) {
    let mut painter = Painter { dark, live, on };
    let mut at = 0;
    while at < page.items.len() {
        at = painter.item(&page.items, at, 1.0, 0.0);
    }
}

struct Painter<'a> {
    dark: bool,
    live: &'a dyn Live,
    on: &'a mut dyn Canvas,
}

impl Painter<'_> {
    fn ink(&self, ink: Ink, alpha: f32) -> Color {
        Color::of(ink, self.dark, alpha)
    }

    /// How much the pointer or the keyboard is at a row or something in it.
    fn lit(&self, row: &[Item]) -> f32 {
        if row.iter().any(|item| self.live.focus(&item.id)) {
            return 1.0;
        }
        self.live.hover(&row[0].id)
    }

    /// Draws the part at `at` and those in it, and returns where the next one is. `lit` is how much
    /// the pointer is at the row it is in.
    fn item(&mut self, items: &[Item], at: usize, alpha: f32, lit: f32) -> usize {
        let item = &items[at];
        if item.rect.within(item.clip).is_empty() && !item.rect.is_empty() {
            return item.end;
        }
        let lit = if item.paper == Paper::Row {
            self.lit(&items[at..item.end])
        } else {
            lit
        };
        let mut alpha = match (item.shy, item.yields) {
            (true, _) => alpha * lit,
            (_, true) => alpha * (1.0 - lit),
            _ => alpha,
        };
        if alpha == 0.0 {
            return item.end;
        }
        if item.faded {
            alpha *= motion::DISABLED_OPACITY as f32;
        }
        let rect = item.rect.snapped(self.on.scale());
        let pressed = match item.paper {
            Paper::Main | Paper::Other if item.act.is_some() => self.live.press(&item.id),
            _ => 0.0,
        };
        if pressed > 0.0 {
            let factor = 1.0 - (1.0 - motion::PRESSED_SCALE as f32) * pressed;
            self.on.shrink(rect, factor);
        }
        self.paper(item, rect, alpha);
        self.content(item, rect, alpha);
        if item.clips {
            self.on.clip(rect.within(item.clip));
        }
        let mut next = at + 1;
        while next < item.end {
            next = self.item(items, next, alpha, lit);
        }
        if item.clips {
            self.on.unclip();
        }
        if pressed > 0.0 {
            self.on.unshrink();
        }
        item.end
    }

    fn paper(&mut self, item: &Item, rect: Rect, alpha: f32) {
        let hover = self.live.hover(&item.id);
        let press = self.live.press(&item.id);
        let state = |plain: Ink, over: Ink, down: Ink, painter: &Self| {
            painter
                .ink(plain, alpha)
                .toward(painter.ink(over, alpha), hover)
                .toward(painter.ink(down, alpha), press)
        };
        let line = space::HAIRLINE;
        let mut corner = radius::CONTROL;
        match item.paper {
            Paper::None => {}
            Paper::Rail => self.on.fill(rect, 0.0, self.ink(colors::RAIL, alpha)),
            Paper::Page => self.on.fill(rect, 0.0, self.ink(colors::CANVAS, alpha)),
            Paper::Scrim => {
                let black = self.ink(colors::BAR_SHADOW, motion::SCRIM_OPACITY as f32);
                self.on.fill(rect, 0.0, black);
            }
            Paper::Divider => self.on.fill(rect, 0.0, self.ink(colors::DIVIDER, alpha)),
            Paper::Card | Paper::Sheet => {
                corner = radius::CARD;
                let fill = if item.paper == Paper::Card {
                    colors::PANEL
                } else {
                    colors::CANVAS
                };
                self.on.fill(rect, corner, self.ink(fill, alpha));
                self.on
                    .edge(rect, corner, line, self.ink(colors::EDGE, alpha));
            }
            Paper::Badge => {
                let fill = self.ink(colors::HOVER, alpha);
                self.on.fill(rect, radius::BADGE, fill);
            }
            Paper::Progress(percent) => {
                corner = rect.h / 2.0;
                self.on.fill(rect, corner, self.ink(colors::TRACK, alpha));
                let here = rect.w * f32::from(percent.unwrap_or_default().min(100)) / 100.0;
                if here > 0.0 {
                    // Never narrower than its round ends.
                    let here = Rect::new(rect.x, rect.y, here.max(rect.h), rect.h);
                    self.on.fill(here, corner, self.ink(colors::ACCENT, alpha));
                }
            }
            Paper::Main => {
                let fill = state(
                    colors::ACTION,
                    colors::ACTION_HOVER,
                    colors::ACTION_PRESSED,
                    self,
                );
                self.on.fill(rect, corner, fill);
            }
            Paper::Other => {
                let fill = state(colors::INSET, colors::HOVER, colors::PRESSED, self);
                self.on.fill(rect, corner, fill);
                self.on
                    .edge(rect, corner, line, self.ink(colors::EDGE, alpha));
            }
            Paper::Row if item.act.is_none() => {}
            Paper::Quiet | Paper::Row => {
                let rect = if item.paper == Paper::Row {
                    rect.inset(space::UNIT)
                } else {
                    rect
                };
                let fill = self
                    .ink(colors::HOVER, alpha * hover)
                    .toward(self.ink(colors::PRESSED, alpha), press);
                if fill.a > 0.0 {
                    self.on.fill(rect, corner, fill);
                }
            }
            Paper::Nav { chosen } => {
                let fill = if chosen {
                    self.ink(colors::SELECTION, alpha)
                } else {
                    self.ink(colors::HOVER, alpha * hover)
                };
                if fill.a > 0.0 {
                    self.on.fill(rect, corner, fill);
                }
            }
            Paper::Track => {
                self.on.fill(rect, corner, self.ink(colors::TRACK, alpha));
                self.on
                    .edge(rect, corner, line, self.ink(colors::EDGE, alpha));
            }
            Paper::Segment { chosen } => {
                corner -= space::BAR;
                if chosen {
                    self.on.fill(rect, corner, self.ink(colors::SEGMENT, alpha));
                } else if hover > 0.0 {
                    let fill = self.ink(colors::HOVER, alpha * hover);
                    self.on.fill(rect, corner, fill);
                }
            }
            Paper::Switch { on } => {
                let t = self.live.on(&item.id, on);
                corner = rect.h / 2.0;
                let track = self
                    .ink(colors::TOGGLE_OFF, alpha)
                    .toward(self.ink(colors::ACCENT, alpha), t);
                self.on.fill(rect, corner, track);
                let margin = (layout::TOGGLE_HEIGHT - layout::THUMB) / 2.0;
                let travel = rect.w - layout::THUMB - 2.0 * margin;
                let thumb = Rect::new(
                    rect.x + margin + travel * t,
                    rect.y + margin,
                    layout::THUMB,
                    layout::THUMB,
                );
                self.on.fill(
                    thumb,
                    layout::THUMB / 2.0,
                    self.ink(colors::ON_ACCENT, alpha),
                );
            }
            Paper::Field => {
                self.on.fill(rect, corner, self.ink(colors::INSET, alpha));
                if self.live.focus(&item.id) {
                    let ring = self.ink(colors::FOCUS, alpha);
                    self.on.edge(rect, corner, space::OPTICAL, ring);
                } else {
                    self.on
                        .edge(rect, corner, line, self.ink(colors::EDGE, alpha));
                }
                return;
            }
        }
        if item.act.is_some() && self.live.focus(&item.id) {
            // Around the part, except where a card or a groove would cut it off.
            let out = match item.paper {
                Paper::Row => -space::UNIT,
                Paper::Segment { .. } => 0.0,
                _ => space::OPTICAL,
            };
            let ring = self.ink(colors::FOCUS, 1.0);
            self.on.edge(
                rect.inset(-out),
                corner + out.max(0.0),
                space::OPTICAL,
                ring,
            );
        }
    }

    fn content(&mut self, item: &Item, rect: Rect, alpha: f32) {
        match &item.content {
            Content::Nothing => {}
            Content::Words {
                words,
                role,
                ink,
                lines,
            } => {
                let color = self.ink(*ink, alpha);
                // In the width they were measured in. A hair less would cut or wrap them.
                let rect = Rect {
                    w: item.rect.w,
                    ..rect
                };
                self.on.write(rect, words, *role, *lines, color);
            }
            Content::Icon(icon, ink) => {
                let color = self.ink(*ink, alpha);
                self.on.icon(rect, *icon, color);
            }
            Content::Picture(picture) => self.on.picture(rect, picture, alpha),
            Content::Field(field) => {
                let dots;
                let (words, ink) = if field.value.is_empty() {
                    (field.placeholder, colors::MUTED)
                } else if field.kind == FieldKind::Secret {
                    dots = "•".repeat(field.value.chars().count());
                    (dots.as_str(), colors::TEXT)
                } else {
                    (field.value.as_str(), colors::TEXT)
                };
                let color = self.ink(ink, alpha);
                self.on.field(rect, words, Some(field.kind.lines()), color);
            }
        }
    }
}

//! The symbols, in a box of 16 by 16, and the logo in its box of 32 by 32.

/// How thick the lines of a symbol are, in its box.
pub const STROKE: f32 = 1.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Logo,
    /// The state in the sidebar.
    Dot,
    History,
    Modes,
    Vocabulary,
    Models,
    Settings,
    Search,
    Copy,
    Check,
    Pencil,
    Plus,
    /// Tries a mode.
    Play,
    Download,
    Trash,
    Lines,
    More,
    /// A button that opens a menu.
    UpDown,
    Alert,
    Lock,
    /// An app whose own icon is not known.
    App,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move(f32, f32),
    Line(f32, f32),
    Curve(f32, f32, f32, f32, f32, f32),
    Close,
}

/// The outline of a symbol.
pub struct Shape {
    /// The side of the box its numbers count in.
    pub side: f32,
    /// Filled, not drawn with a line.
    pub solid: bool,
    pub steps: Vec<Step>,
}

impl Icon {
    pub fn shape(self) -> Shape {
        let mut p = Pen::default();
        match self {
            Self::Logo => {
                p.closed(&[(0.0, 14.0), (8.0, 4.0), (8.0, 22.0)]);
                p.closed(&[(12.0, 10.0), (19.0, 0.0), (19.0, 22.0), (12.0, 32.0)]);
                p.closed(&[(23.0, 9.0), (31.0, 12.0), (31.0, 17.0), (23.0, 27.0)]);
            }
            Self::Dot => p.circle(8.0, 8.0, 8.0),
            Self::History => {
                p.arc(8.4, 8.0, 5.9, -150.0, 150.0);
                p.line(&[(2.2, 2.6), (2.6, 5.6), (5.6, 5.3)]);
                p.line(&[(8.4, 4.8), (8.4, 8.2), (10.8, 9.6)]);
            }
            Self::Modes => {
                p.line(&[(1.9, 4.7), (8.3, 4.7)]);
                p.circle(10.2, 4.7, 1.8);
                p.line(&[(12.1, 4.7), (14.1, 4.7)]);
                p.line(&[(1.9, 11.3), (3.9, 11.3)]);
                p.circle(5.8, 11.3, 1.8);
                p.line(&[(7.7, 11.3), (14.1, 11.3)]);
            }
            Self::Vocabulary => {
                p.rounded(3.1, 2.0, 9.8, 12.0, 1.6);
                p.line(&[(3.2, 11.2), (12.8, 11.2)]);
            }
            Self::Models => {
                p.closed(&[(8.0, 2.2), (14.0, 5.4), (8.0, 8.6), (2.0, 5.4)]);
                p.line(&[(2.0, 8.6), (8.0, 11.8), (14.0, 8.6)]);
            }
            Self::Settings => {
                p.circle(8.0, 8.0, 2.6);
                for eighth in 0..8 {
                    let (sin, cos) = (eighth as f32 * 45.0).to_radians().sin_cos();
                    p.line(&[
                        (8.0 + 4.9 * cos, 8.0 + 4.9 * sin),
                        (8.0 + 6.7 * cos, 8.0 + 6.7 * sin),
                    ]);
                }
            }
            Self::Search => {
                p.circle(7.1, 7.1, 4.8);
                p.line(&[(10.7, 10.7), (13.8, 13.8)]);
            }
            Self::Copy => {
                p.rounded(5.5, 5.5, 8.3, 8.3, 1.8);
                p.line(&[(3.6, 10.5), (3.2, 10.5)]);
                p.curve((3.2, 10.5), (2.5, 10.5), (2.2, 10.0), (2.2, 9.4));
                p.on(&[(2.2, 3.7)]);
                p.bend((2.2, 2.7), (2.7, 2.2), (3.7, 2.2));
                p.on(&[(9.4, 2.2)]);
                p.bend((10.0, 2.2), (10.5, 2.5), (10.5, 3.2));
                p.on(&[(10.5, 3.6)]);
            }
            Self::Check => p.line(&[(3.2, 8.4), (6.5, 11.7), (12.9, 4.7)]),
            Self::Pencil => {
                p.closed(&[
                    (2.6, 13.4),
                    (3.3, 10.4),
                    (10.9, 2.8),
                    (13.2, 5.1),
                    (5.6, 12.7),
                ]);
            }
            Self::Plus => {
                p.line(&[(8.0, 3.2), (8.0, 12.8)]);
                p.line(&[(3.2, 8.0), (12.8, 8.0)]);
            }
            Self::Play => p.closed(&[(4.6, 3.0), (12.8, 8.0), (4.6, 13.0)]),
            Self::Download => {
                p.line(&[(8.0, 2.4), (8.0, 10.4)]);
                p.line(&[(4.8, 7.3), (8.0, 10.5), (11.2, 7.3)]);
                p.line(&[(3.4, 13.4), (12.6, 13.4)]);
            }
            Self::Trash => {
                p.line(&[(2.8, 4.4), (13.2, 4.4)]);
                p.line(&[(6.0, 4.2), (6.4, 2.4), (9.6, 2.4), (10.0, 4.2)]);
                p.line(&[(4.0, 4.6), (4.6, 13.6), (11.4, 13.6), (12.0, 4.6)]);
            }
            Self::Lines => {
                p.line(&[(2.2, 4.0), (13.8, 4.0)]);
                p.line(&[(2.2, 8.0), (13.8, 8.0)]);
                p.line(&[(2.2, 12.0), (9.4, 12.0)]);
            }
            Self::More => {
                for x in [3.2, 8.0, 12.8] {
                    p.circle(x, 8.0, 0.6);
                }
            }
            Self::UpDown => {
                p.line(&[(5.2, 6.0), (8.0, 3.2), (10.8, 6.0)]);
                p.line(&[(5.2, 10.0), (8.0, 12.8), (10.8, 10.0)]);
            }
            Self::Alert => {
                p.circle(8.0, 8.0, 6.2);
                p.line(&[(8.0, 4.9), (8.0, 8.4)]);
                p.line(&[(8.0, 10.95), (8.0, 11.05)]);
            }
            Self::Lock => {
                p.rounded(3.2, 7.0, 9.6, 6.8, 1.6);
                p.line(&[(5.1, 7.0), (5.1, 5.1)]);
                p.bend((5.1, 1.3), (10.9, 1.3), (10.9, 5.1));
                p.on(&[(10.9, 7.0)]);
            }
            Self::App => {
                p.rounded(2.2, 3.0, 11.6, 10.0, 1.8);
                p.line(&[(2.2, 6.2), (13.8, 6.2)]);
            }
        }
        Shape {
            side: if self == Self::Logo { 32.0 } else { 16.0 },
            solid: matches!(self, Self::Logo | Self::Dot),
            steps: p.steps,
        }
    }
}

type Point = (f32, f32);

#[derive(Default)]
struct Pen {
    steps: Vec<Step>,
}

impl Pen {
    fn line(&mut self, points: &[Point]) {
        self.steps.push(Step::Move(points[0].0, points[0].1));
        self.on(&points[1..]);
    }

    /// Goes on from where the pen is.
    fn on(&mut self, points: &[Point]) {
        self.steps
            .extend(points.iter().map(|&(x, y)| Step::Line(x, y)));
    }

    fn bend(&mut self, a: Point, b: Point, to: Point) {
        self.steps.push(Step::Curve(a.0, a.1, b.0, b.1, to.0, to.1));
    }

    fn curve(&mut self, from: Point, a: Point, b: Point, to: Point) {
        self.steps.push(Step::Move(from.0, from.1));
        self.bend(a, b, to);
    }

    fn closed(&mut self, points: &[Point]) {
        self.line(points);
        self.steps.push(Step::Close);
    }

    /// From `start` to `end` in degrees, clockwise from the right.
    fn arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, end: f32) {
        let parts = ((end - start).abs() / 90.0).ceil().max(1.0);
        let step = ((end - start) / parts).to_radians();
        let reach = 4.0 / 3.0 * (step / 4.0).tan() * r;
        let at = |angle: f32| {
            let (sin, cos) = angle.sin_cos();
            ((cx + r * cos, cy + r * sin), (-sin * reach, cos * reach))
        };
        let mut angle = start.to_radians();
        let ((x, y), _) = at(angle);
        self.steps.push(Step::Move(x, y));
        for _ in 0..parts as usize {
            let (from, out) = at(angle);
            angle += step;
            let (to, into) = at(angle);
            self.bend(
                (from.0 + out.0, from.1 + out.1),
                (to.0 - into.0, to.1 - into.1),
                to,
            );
        }
    }

    fn circle(&mut self, cx: f32, cy: f32, r: f32) {
        // It ends where it started. Closing it would add a line too short to have a direction, and
        // Wine draws that as a spike.
        self.arc(cx, cy, r, 0.0, 360.0);
    }

    fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let (right, bottom) = (x + w, y + h);
        // How far a curve's handle is from the corner for a quarter circle.
        let k = r * 0.448;
        self.line(&[(x + r, y), (right - r, y)]);
        self.bend((right - k, y), (right, y + k), (right, y + r));
        self.on(&[(right, bottom - r)]);
        self.bend(
            (right, bottom - k),
            (right - k, bottom),
            (right - r, bottom),
        );
        self.on(&[(x + r, bottom)]);
        self.bend((x + k, bottom), (x, bottom - k), (x, bottom - r));
        self.on(&[(x, y + r)]);
        self.bend((x, y + k), (x + k, y), (x + r, y));
        self.steps.push(Step::Close);
    }
}

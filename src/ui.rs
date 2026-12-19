use crate::mark;
use ab_glyph::{point, Font, FontArc, ScaleFont};
use tiny_skia::*;

pub const W: i32 = 372;
pub const H: i32 = 178;
pub const M: i32 = 16;
const INK: u32 = 0xf5f5f6;
const GRAY: u32 = 0xb3b5bc;
const MINT: u32 = 0xb4efd7;
const PAPER: u32 = 0x232428;
#[derive(Default, Clone, PartialEq)]
pub enum View {
    #[default]
    Idle,
    About,
    Busy,
    Ready(String, usize, String),
    Confirm(String),
    Report(crate::clean::Report, usize),
    SaveError(String),
    Saved(String, bool),
    Error(String),
    Keys(String),
}
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    #[default]
    None,
    Hide,

    Open,
    Copy,
    Replace,
    Commit,
    Next,
    Prev,
    Info,
    Again,
    Back,
    Folder,
    Move,
    Project,
}

pub const PAGE: usize = 5;
pub fn height(v: &View) -> i32 {
    match v {
        View::Report(report, _) => 186 + 22 * report.risks.len().clamp(1, PAGE) as i32,
        _ => H,
    }
}
pub fn hit(v: &View, x: i32, y: i32) -> Hit {
    let h = height(v);
    if !(0..W).contains(&x) || !(0..h).contains(&y) {
        return Hit::None;
    }
    if *v == View::Idle {
        return Hit::Open;
    }
    if y < 46 {
        return if x < 326 {
            Hit::Move
        } else if matches!(v, View::Report(..) | View::Confirm(_) | View::SaveError(_)) {
            Hit::Back
        } else {
            Hit::Hide
        };
    }
    match v {
        View::Confirm(_) if (125..161).contains(&y) => match x {
            118..220 => Hit::Back,
            232..352 => Hit::Commit,
            _ => Hit::None,
        },
        View::Report(r, page) if (h - 53..h - 17).contains(&y) => match x {
            250..352 => Hit::Back,
            16..64 if *page > 0 => Hit::Prev,
            128..178 if (page + 1) * PAGE < r.risks.len() => Hit::Next,
            _ => Hit::None,
        },
        View::SaveError(_) if y >= 119 => Hit::Back,
        View::About if y >= 119 => {
            if x < 200 {
                Hit::Project
            } else {
                Hit::Back
            }
        }
        View::Ready(..) if (48..112).contains(&y) => Hit::Info,
        View::Ready(..) if (119..169).contains(&y) => match x {
            0..=94 => Hit::Again,
            95..=226 => Hit::Replace,
            _ => Hit::Copy,
        },
        View::Keys(..) if y >= 119 => Hit::Back,
        View::Error(..) if y >= 119 => Hit::Open,
        View::Saved(..) if y >= 119 => {
            if x < 220 {
                Hit::Folder
            } else {
                Hit::Again
            }
        }
        _ => Hit::None,
    }
}
pub struct Fonts([FontArc; 2]);
impl Fonts {
    pub fn load() -> Option<Self> {
        let path = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
        let load = |n: &str| FontArc::try_from_vec(std::fs::read(path.join(n)).ok()?).ok();
        Some(Self([load("segoeui.ttf")?, load("seguisb.ttf")?]))
    }
}
struct Canvas<'a> {
    map: Pixmap,
    tr: Transform,
    s: f32,
    f: &'a Fonts,
    hover: Hit,
}
fn color(n: u32, a: u8) -> Color {
    Color::from_rgba8((n >> 16) as u8, (n >> 8) as u8, n as u8, a)
}
fn paint(n: u32, a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(n, a));
    p
}
fn rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut b = PathBuilder::new();
    let a = x + w;
    let d = y + h;
    let k = r * 0.448;
    b.move_to(x + r, y);
    b.line_to(a - r, y);
    b.cubic_to(a - k, y, a, y + k, a, y + r);
    b.line_to(a, d - r);
    b.cubic_to(a, d - k, a - k, d, a - r, d);
    b.line_to(x + r, d);
    b.cubic_to(x + k, d, x, d - k, x, d - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + k, x + k, y, x + r, y);
    b.close();
    b.finish().unwrap()
}
impl Canvas<'_> {
    fn fill(&mut self, path: &Path, p: Paint) {
        self.map
            .fill_path(path, &p, FillRule::Winding, self.tr, None)
    }
    fn stroke(&mut self, path: &Path, p: Paint, width: f32) {
        let st = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.map.stroke_path(path, &p, &st, self.tr, None)
    }
    fn line(&mut self, pts: &[(f32, f32)], n: u32, width: f32) {
        let mut b = PathBuilder::new();
        b.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            b.line_to(x, y)
        }
        self.stroke(&b.finish().unwrap(), paint(n, 255), width)
    }
    fn circle(&mut self, x: f32, y: f32, r: f32, n: u32) {
        self.fill(&PathBuilder::from_circle(x, y, r).unwrap(), paint(n, 255))
    }
    fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, n: u32, t: &str) {
        let font = &self.f.0[bold as usize];
        let f =
            font.as_scaled(font.height_unscaled() / font.units_per_em().unwrap() * size * self.s);
        let len = |s: &str| s.chars().map(|c| f.h_advance(f.glyph_id(c))).sum::<f32>();
        let mut t = t.to_string();
        let max = if y == 27. { 290. } else { 332. };
        if len(&t) > max * self.s {
            let mut width = 0.;
            t = t
                .chars()
                .take_while(|&c| {
                    width += f.h_advance(f.glyph_id(c));
                    width < (max - size) * self.s
                })
                .collect();
            t.push('…')
        }
        let mut pos = point(
            ((x.abs() + M as f32) * self.s - if x < 0. { len(&t) / 2. } else { 0. }).round(),
            ((y + M as f32) * self.s + (f.ascent() + f.descent()) / 2.).round(),
        );
        let (w, h) = (self.map.width() as i32, self.map.height() as i32);
        let pixels = self.map.data_mut();
        for c in t.chars() {
            let mut g = f.scaled_glyph(c);
            g.position = pos;
            pos.x += f.h_advance(g.id);
            if let Some(o) = font.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|i, j, a| {
                    let (x, y) = (i as i32 + b.min.x as i32, j as i32 + b.min.y as i32);
                    if x >= 0 && x < w && y >= 0 && y < h {
                        let k = ((y * w + x) * 4) as usize;
                        for (idx, v) in [(0, n >> 16), (1, n >> 8), (2, n)] {
                            let d = pixels[k + idx] as f32;
                            pixels[k + idx] = (d + ((v as u8) as f32 - d) * a).round() as u8;
                        }
                    }
                })
            }
        }
    }

    fn button(&mut self, x: f32, w: f32, t: &str, id: Hit, primary: bool) {
        let hover = id == self.hover;
        let bg = match (primary, hover) {
            (true, true) => MINT,
            (true, false) => INK,
            (false, true) => 0x47494f,
            _ => 0x35363b,
        };
        let bg = if id == Hit::Commit {
            if hover {
                0xffb5a9
            } else {
                0xf49e90
            }
        } else {
            bg
        };
        let y = self.map.height() as f32 / self.s - 2. * M as f32 - 53.;
        self.fill(&rect(x, y, w, 36., 10.), paint(bg, 255));
        self.text(
            -(x + w / 2.),
            y + 17.,
            13.5,
            true,
            if primary { PAPER } else { INK },
            t,
        )
    }
    fn link(&mut self, x: f32, y: f32, title: &str, id: Hit) {
        self.text(
            x,
            y,
            13.5,
            true,
            if id == self.hover { MINT } else { GRAY },
            title,
        )
    }
    fn surface(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, drag: bool) {
        for i in (1..=12).rev() {
            let v = i as f32;
            self.fill(
                &rect(x - v, y + 3. - v, w + 2. * v, h + 2. * v, r + v),
                paint(
                    0x050609,
                    if i < 4 {
                        9
                    } else if i < 8 {
                        4
                    } else {
                        1
                    },
                ),
            )
        }
        let bg = rect(x, y, w, h, r);
        self.fill(&bg, paint(if drag { 0x202f2e } else { PAPER }, 255));
        self.stroke(
            &bg,
            if drag {
                paint(MINT, 220)
            } else {
                paint(0xffffff, 34)
            },
            1.,
        )
    }
    fn glyph(&mut self, x: f32, y: f32, size: f32) {
        let logo = mark::glyph((size * self.s).round() as u32);
        self.map.draw_pixmap(
            ((M as f32 + x) * self.s).round() as i32,
            ((M as f32 + y) * self.s).round() as i32,
            logo.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        )
    }
}
pub fn render(
    f: &Fonts,
    s: f32,
    v: &View,
    keys: &str,
    hover: Hit,
    expand: f32,
    drag: bool,
) -> Pixmap {
    let h = height(v);
    let mut c = Canvas {
        map: Pixmap::new(
            ((W + M * 2) as f32 * s).round() as u32,
            ((h + M * 2) as f32 * s).round() as u32,
        )
        .unwrap(),
        s,
        f,
        hover,
        tr: Transform::from_scale(s, s).pre_translate(M as f32, M as f32),
    };
    // Keep the window and its midpoint fixed. Only the visible surface expands.
    if matches!(v, View::Idle | View::Busy) || drag {
        let busy = *v == View::Busy;
        let t = if busy {
            1.
        } else {
            expand * expand * (3. - 2. * expand)
        };
        let w = 158. + 108. * t;
        let h = 48. + 22. * t;
        let left = (372. - w) / 2.;
        c.surface(left, 89. - h / 2., w, h, h / 2., drag);
        c.glyph(left + 17. + 4. * t, 74. - 2. * t, 31. + 4. * t);
        c.text(
            left + 56. + 9. * t,
            88. - 10. * t,
            16.,
            true,
            INK,
            if busy {
                "Checking file…"
            } else if drag && t > 0.5 {
                "Release to clean"
            } else {
                "Drop a file"
            },
        );
        if t > 0.36 {
            let amt = ((t - 0.36) / 0.64).min(1.);
            let mix = |a: u32, b: u32| (a as f32 + (b as f32 - a as f32) * amt) as u32;
            let faded = (mix(35, 179) << 16) + (mix(36, 181) << 8) + mix(40, 188);
            c.text(
                left + 56. + 9. * t,
                95. + 7. * t,
                13.,
                false,
                faded,
                if busy {
                    "Verifying file contents"
                } else if drag {
                    "Remove file properties"
                } else {
                    "or click to browse"
                },
            );
            if !busy && t > 0.68 {
                let x = 372. - left - 36.;
                let shade = if drag { MINT } else { faded };
                c.line(&[(x, 80.), (x, 92.)], shade, 1.65);
                c.line(&[(x - 5., 87.), (x, 92.), (x + 5., 87.)], shade, 1.65);
                c.line(
                    &[(x - 8., 94.), (x - 8., 97.), (x + 8., 97.), (x + 8., 94.)],
                    shade,
                    1.65,
                )
            }
        }
        return c.map;
    }
    c.surface(0., 0., 372., h as f32, 20., false);
    if hover == Hit::Hide {
        c.circle(344., 28., 14., 0x38393e)
    }
    c.line(&[(339., 23.), (349., 33.)], GRAY, 1.55);
    c.line(&[(349., 23.), (339., 33.)], GRAY, 1.55);
    match v {
        View::About => {
            c.glyph(17., 12., 32.);
            c.text(56., 27., 17., true, INK, "Wisp");
            c.text(109., 27., 13., false, GRAY, env!("CARGO_PKG_VERSION"));
            c.text(20., 66., 15., true, INK, "Local metadata removal");
            c.text(20., 92., 14., false, GRAY, "DOCX, DOC, XLSX and XLS");
            c.link(20., 142., "View on GitHub", Hit::Project);
            c.button(250., 102., "Back", Hit::Back, false);
        }
        View::Confirm(file) => {
            c.text(20., 27., 13., false, GRAY, file);
            c.text(20., 61., 19., true, INK, "Replace the original?");
            c.text(
                20.,
                92.,
                14.,
                false,
                GRAY,
                "This will overwrite the file. You can’t undo it.",
            );
            c.button(118., 102., "Cancel", Hit::Back, false);
            c.button(232., 120., "Replace", Hit::Commit, true);
        }
        View::Report(report, page) => {
            c.text(20., 28., 18., true, INK, "Properties removed");
            for ((x, label), count) in [(20., "Core"), (119., "Extended"), (251., "Custom")]
                .into_iter()
                .zip(report.counts)
            {
                c.text(x, 62., 13.5, false, GRAY, label);
                let offset = match label {
                    "Core" => 40.,
                    "Extended" => 67.,
                    _ => 59.,
                };
                c.text(x + offset, 62., 14., true, INK, &count.to_string());
            }
            c.line(&[(20., 86.), (352., 86.)], 0x414246, 1.);
            if report.risks.is_empty() {
                c.text(20., 107., 14., true, INK, "No other items detected");
                c.text(
                    20.,
                    131.,
                    13.5,
                    false,
                    GRAY,
                    "Review the contents before sharing.",
                );
            } else {
                c.text(20., 107., 14., true, 0xf2c28d, "Still in the document");
                for (i, item) in report.risks.iter().skip(page * PAGE).take(PAGE).enumerate() {
                    c.text(20., 131. + i as f32 * 22., 13.5, false, INK, item);
                }
            }
            if report.risks.len() > PAGE {
                let y = h as f32 - 36.;
                if *page > 0 {
                    c.link(20., y, "Prev", Hit::Prev);
                }
                c.text(
                    -91.,
                    y,
                    13.,
                    false,
                    GRAY,
                    &format!("{} / {}", page + 1, report.risks.len().div_ceil(PAGE)),
                );
                if (page + 1) * PAGE < report.risks.len() {
                    c.link(133., y, "Next", Hit::Next);
                }
            }
            c.button(250., 102., "Back", Hit::Back, false);
        }
        View::Ready(file, n, warn) => {
            c.text(20., 27., 13., false, GRAY, file);
            c.text(
                20.,
                61.,
                19.,
                true,
                INK,
                &format!("Properties removed: {n}"),
            );
            c.link(287., 62., "Report", Hit::Info);
            c.line(&[(339., 59.), (343., 63.), (339., 67.)], GRAY, 1.5);
            let ok = warn.is_empty();
            if !ok {
                let amber = 0xf2c28d;
                c.line(
                    &[(27., 86.), (20., 99.), (34., 99.), (27., 86.)],
                    amber,
                    1.35,
                );
                c.line(&[(27., 91.), (27., 94.)], amber, 1.35);
                c.circle(27., 96.5, 0.85, amber)
            }
            c.text(
                if ok { 20. } else { 42. },
                92.,
                13.5,
                false,
                if ok { GRAY } else { 0xf2c28d },
                if ok {
                    "Review the contents before sharing."
                } else {
                    warn
                },
            );
            c.link(20., 142., "New file", Hit::Again);
            c.button(96., 130., "Replace original", Hit::Replace, false);
            c.button(236., 118., "Save a copy", Hit::Copy, true);
        }
        View::Saved(file, replaced) => {
            c.glyph(17., 12., 32.);
            c.text(
                20.,
                64.,
                19.,
                true,
                INK,
                if *replaced {
                    "Original replaced"
                } else {
                    "Copy saved"
                },
            );
            c.text(20., 92., 13.5, false, GRAY, file);
            c.link(20., 142., "Open folder", Hit::Folder);
            c.button(236., 118., "New file", Hit::Again, true);
        }
        View::SaveError(msg) | View::Error(msg) => {
            let saving = matches!(v, View::SaveError(_));
            c.text(
                20.,
                29.,
                18.,
                true,
                0xffb8a6,
                if saving {
                    "Could not save the file"
                } else {
                    "Unable to clean this file"
                },
            );
            let mut line = String::new();
            let mut y = 61.;
            for w in msg.split_whitespace() {
                if line.chars().count() + w.chars().count() > 45 {
                    c.text(20., y, 13.5, false, GRAY, line.trim());
                    line.clear();
                    y += 20.
                }
                line.push_str(w);
                line.push(' ')
            }
            c.text(20., y, 13.5, false, GRAY, line.trim());
            if saving {
                c.button(250., 102., "Back", Hit::Back, false)
            } else {
                c.button(198., 156., "Choose another file", Hit::Open, true);
            }
        }
        View::Keys(note) => {
            c.text(20., 29., 18., true, INK, "Set a keyboard shortcut");
            c.text(
                20.,
                60.,
                13.5,
                false,
                GRAY,
                "Press Ctrl, Alt or both with a letter from A to Z.",
            );
            c.text(
                20.,
                81.,
                13.5,
                false,
                GRAY,
                "Shift is optional. Changes save automatically.",
            );
            if !note.is_empty() {
                c.text(20., 104., 13., true, 0xffb8a6, note)
            }
            c.text(20., 142., 14., true, MINT, keys);
            c.button(254., 100., "Cancel", Hit::Back, false);
        }
        _ => {}
    }
    c.map
}

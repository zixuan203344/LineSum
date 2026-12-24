//! A box's origin is its left edge on the mathematical axis (y=0).
//! Separate ascent and descent keep superscripts and fractions aligned.
use super::parser::{Node, Style};
use eframe::egui::{
    self, Color32, FontFamily, FontId, Pos2, Shape, Stroke, pos2,
    text::{Fonts, LayoutJob, TextFormat},
    vec2,
};

#[derive(Default)]
pub(super) struct MathBox {
    pub width: f32,
    pub up: f32,
    pub down: f32,
    pub shapes: Vec<Shape>,
}

impl MathBox {
    pub fn height(&self) -> f32 {
        self.up + self.down
    }

    fn put(&mut self, child: Self, x: f32, y: f32) {
        self.width = self.width.max(x + child.width);
        self.up = self.up.max(child.up - y);
        self.down = self.down.max(child.down + y);
        self.shapes
            .extend(child.shapes.into_iter().map(|mut shape| {
                shape.translate(vec2(x, y));
                shape
            }));
    }

    fn path(&mut self, points: Vec<Pos2>, stroke: Stroke) {
        self.shapes.push(Shape::line(points, stroke));
    }

    pub fn paint(&self, painter: &egui::Painter, axis: Pos2) {
        painter.extend(self.shapes.iter().cloned().map(|mut s| {
            s.translate(axis.to_vec2());
            s
        }));
    }
}

pub(super) struct Typesetter<'a> {
    pub fonts: &'a Fonts,
    pub family: FontFamily,
    pub color: Color32,
}

fn small(em: f32, factor: f32) -> f32 {
    (em * factor).round().max(8.)
}

impl Typesetter<'_> {
    fn stroke(&self, em: f32) -> Stroke {
        Stroke::new((em * 0.06).max(0.9), self.color)
    }

    fn text(&self, text: &str, style: Style, em: f32) -> MathBox {
        let size = if style == Style::Large { em * 1.55 } else { em };
        let mut id = FontId::new(size, self.family.clone());
        if !self.fonts.has_glyphs(&id, text) {
            id.family = FontFamily::Proportional;
        }
        let mut job = LayoutJob::default();
        job.append(
            text,
            0.,
            TextFormat {
                font_id: id,
                color: self.color,
                italics: style == Style::Italic,
                ..Default::default()
            },
        );
        let g = self.fonts.layout_job(job);
        let h = g.size().y * 0.5;
        let gap = match style {
            Style::Operator => em * 0.13,
            Style::Large => em * 0.08,
            _ => 0.,
        };
        let width = g.size().x
            + gap * 2.
            + if style == Style::Italic {
                em * 0.065
            } else {
                0.
            };
        let mut shapes = vec![Shape::galley(pos2(gap, -h), g, self.color)];
        if style == Style::Bold {
            let mut extra = shapes[0].clone();
            extra.translate(vec2((em * 0.05).max(0.8), 0.));
            shapes.push(extra);
        }
        MathBox {
            width,
            up: h,
            down: h,
            shapes,
        }
    }

    pub fn layout(&self, node: &Node, em: f32) -> MathBox {
        let mut out = MathBox::default();
        let gap = (0.1 * em).max(1.);
        let stroke = self.stroke(em);
        match node {
            Node::Text(s, style) => return self.text(s, *style, em),
            Node::Space(spacing) => out.width = *spacing * em,
            Node::Row(nodes) => {
                for n in nodes {
                    if let Node::Space(space) = n {
                        out.width = (out.width + space * em).max(0.);
                    } else {
                        out.put(self.layout(n, em), out.width, 0.);
                    }
                }
            }
            Node::Fraction(top, bottom) => {
                let num = self.layout(top, small(em, 0.9));
                let den = self.layout(bottom, small(em, 0.9));
                let w = num.width.max(den.width) + gap * 3.;
                out.width = w;
                let a = vec2((w - num.width) * 0.5, -gap - num.down);
                let b = vec2((w - den.width) * 0.5, gap + den.up);
                out.put(num, a.x, a.y);
                out.put(den, b.x, b.y);
                out.shapes
                    .push(Shape::line_segment([pos2(0., 0.), pos2(w, 0.)], stroke));
            }
            Node::Root(index, inner) => {
                let child = self.layout(inner, em);
                let index = index.as_ref().map(|i| self.layout(i, small(em, 0.6)));
                let offset = index.as_ref().map_or(0., |i| (i.width - 0.22 * em).max(0.));
                let x = offset + em * 0.7;
                let top = -child.up.max(0.42 * em) - gap;
                let low = child.down.max(0.36 * em);
                let end = x + child.width + gap;
                out.put(child, x, 0.);
                out.path(
                    vec![
                        pos2(offset, 0.),
                        pos2(offset + em * 0.14, -em * 0.08),
                        pos2(offset + em * 0.33, low),
                        pos2(x - gap, top),
                        pos2(end, top),
                    ],
                    stroke,
                );
                out.up = -top + stroke.width;
                out.down = low + stroke.width;
                out.width = end;
                if let Some(i) = index {
                    let y = -i.down - 0.12 * em;
                    out.put(i, 0., y);
                }
            }
            Node::Scripts {
                base,
                sup,
                sub,
                limits,
            } => {
                let main = self.layout(base, em);
                let script = |n: &Node| self.layout(n, small(em, 0.72));
                let high = sup.as_deref().map(script);
                let low = sub.as_deref().map(script);
                let (w, up, down) = (main.width, main.up, main.down);
                if *limits {
                    let width = w
                        .max(high.as_ref().map_or(0., |s| s.width))
                        .max(low.as_ref().map_or(0., |s| s.width));
                    out.put(main, (width - w) * 0.5, 0.);
                    if let Some(s) = high {
                        let p = vec2((width - s.width) * 0.5, -up - s.down);
                        out.put(s, p.x, p.y);
                    }
                    if let Some(s) = low {
                        let p = vec2((width - s.width) * 0.5, down + s.up);
                        out.put(s, p.x, p.y);
                    }
                } else {
                    out.put(main, 0., 0.);
                    let x = w + 0.02 * em;
                    if let Some(s) = high {
                        let y = (up * 0.76).max(s.down + 0.035 * em);
                        out.put(s, x, -y);
                    }
                    if let Some(s) = low {
                        let y = (down * 0.76).max(s.up + 0.035 * em);
                        out.put(s, x, y);
                    }
                }
            }
            Node::Delimited(left, inner, right) => {
                let child = self.layout(inner, em);
                let h = (child.height() * 0.5).max(em * 0.5) + gap;
                let y = (child.up - child.down) * 0.5;
                out.put(self.fence(left, em, h), 0., 0.);
                out.put(child, out.width, y);
                out.put(self.fence(right, em, h), out.width, 0.);
            }
            Node::Matrix(rows) => {
                let mut widths = vec![0_f32; rows.iter().map(Vec::len).max().unwrap_or(0)];
                let mut lines = Vec::new();
                let mut height = 0.;
                for row in rows {
                    let mut cells = Vec::new();
                    let (mut up, mut down) = (em * 0.4, em * 0.4);
                    for (node, width) in row.iter().zip(&mut widths) {
                        let cell = self.layout(node, small(em, 0.92));
                        *width = width.max(cell.width);
                        up = up.max(cell.up);
                        down = down.max(cell.down);
                        cells.push(cell);
                    }
                    lines.push((height + up, cells));
                    height += up + down + gap;
                }
                let half = (height - gap) * 0.5;
                out.up = half;
                out.down = half;
                for (y, cells) in lines {
                    let mut x = 0.;
                    for (cell, &w) in cells.into_iter().zip(&widths) {
                        let left = x + (w - cell.width) * 0.5;
                        out.put(cell, left, y - half);
                        x += w + em * 0.6;
                    }
                }
            }
            Node::Accent(kind, base) => {
                out = self.layout(base, em);
                let w = out.width;
                let y = -out.up;
                let rise = em * 0.15;
                let mid = w * 0.5;
                let p = |x, dy| pos2(x, y + dy);
                match kind.as_str() {
                    "underline" => {
                        out.path(vec![pos2(0., out.down), pos2(w, out.down)], stroke);
                        out.down += gap;
                        return out;
                    }
                    "dot" | "ddot" => {
                        let sep = if kind == "dot" { 0. } else { gap * 1.4 };
                        out.shapes.push(Shape::circle_filled(
                            p(mid - sep, 0.),
                            gap * 0.74,
                            self.color,
                        ));
                        if sep > 0. {
                            out.shapes.push(Shape::circle_filled(
                                p(mid + sep, 0.),
                                gap * 0.74,
                                self.color,
                            ));
                        }
                    }
                    "hat" => out.path(vec![p(0., 0.), p(mid, -rise), p(w, 0.)], stroke),
                    "check" | "breve" => {
                        out.path(vec![p(0., -rise), p(mid, 0.), p(w, -rise)], stroke)
                    }
                    "tilde" => out.path(
                        vec![p(0., 0.), p(w * 0.3, -rise), p(w * 0.7, 0.), p(w, -rise)],
                        stroke,
                    ),
                    "vec" | "overrightarrow" | "overleftarrow" => {
                        let (tip, sign) = if kind == "overleftarrow" {
                            (0., 1.)
                        } else {
                            (w, -1.)
                        };
                        out.path(vec![p(0., 0.), p(w, 0.)], stroke);
                        out.path(
                            vec![
                                p(tip + sign * rise, -rise * 0.7),
                                p(tip, 0.),
                                p(tip + sign * rise, rise * 0.7),
                            ],
                            stroke,
                        );
                    }
                    _ => out.path(vec![p(0., 0.), p(w, 0.)], stroke),
                }
                out.up += rise + gap;
            }
        }
        out
    }

    // Geometric fences grow vertically with fractions and matrix rows, not
    // horizontally as a scaled text glyph would.
    fn fence(&self, s: &str, em: f32, h: f32) -> MathBox {
        if s.is_empty() {
            return MathBox::default();
        }
        let w = em * 0.5;
        let mut b = MathBox {
            width: w,
            up: h,
            down: h,
            ..Default::default()
        };
        let flip = matches!(s, ")" | "]" | "}" | "⟩" | ">" | "⌉" | "⌋");
        let p = |x: f32, y: f32| pos2(if flip { w * (1. - x) } else { w * x }, h * y);
        let stroke = self.stroke(em);
        match s {
            "(" | ")" => b.path(
                (0..=20)
                    .map(|i| {
                        let t = i as f32 * 0.1 - 1.;
                        p(0.24 + 0.53 * t * t, t)
                    })
                    .collect(),
                stroke,
            ),
            "[" | "]" => b.path(
                vec![p(0.83, -1.), p(0.26, -1.), p(0.26, 1.), p(0.83, 1.)],
                stroke,
            ),
            "⌈" | "⌉" => b.path(vec![p(0.83, -1.), p(0.26, -1.), p(0.26, 1.)], stroke),
            "⌊" | "⌋" => b.path(vec![p(0.26, -1.), p(0.26, 1.), p(0.83, 1.)], stroke),
            "{" | "}" => b.path(
                vec![
                    p(0.9, -1.),
                    p(0.58, -0.95),
                    p(0.46, -0.83),
                    p(0.46, -0.15),
                    p(0.35, -0.05),
                    p(0.03, 0.),
                    p(0.35, 0.05),
                    p(0.46, 0.15),
                    p(0.46, 0.83),
                    p(0.58, 0.95),
                    p(0.9, 1.),
                ],
                stroke,
            ),
            "⟨" | "⟩" | "<" | ">" => b.path(vec![p(0.9, -1.), p(0.15, 0.), p(0.9, 1.)], stroke),
            "|" => b.path(vec![p(0.5, -1.), p(0.5, 1.)], stroke),
            "‖" => {
                for x in [0.3, 0.7] {
                    b.path(vec![p(x, -1.), p(x, 1.)], stroke);
                }
            }
            _ => return self.text(s, Style::Normal, em),
        }
        b
    }
}

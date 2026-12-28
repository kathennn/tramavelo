//! A small SVG reader: static artwork becomes native path operations.
//!
//! Only what a 2D motion scene can actually draw is read: `path`, `rect`,
//! `circle`, `ellipse`, `line`, `polyline` and `polygon` inside nested `g`
//! elements, with `transform`, `fill`, `stroke`, `stroke-width`, `opacity`,
//! `fill-opacity` and `stroke-opacity`. Text, images, gradients, masks and
//! filters are skipped, not approximated.

use super::format::Op;

/// One filled or stroked outline, in the SVG's own user units.
pub(super) struct Item {
    pub ops: Vec<Op>,
    pub fill: Option<[u8; 4]>,
    pub stroke: Option<([u8; 4], f32)>,
}

/// A parsed drawing: its viewBox size and its outlines, in document order.
pub(super) struct Artwork {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy)]
pub(super) struct Affine {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Affine {
    fn is_identity(self) -> bool {
        self.a == 1. && self.b == 0. && self.c == 0. && self.d == 1. && self.e == 0. && self.f == 0.
    }

    const IDENTITY: Affine = Affine {
        a: 1.,
        b: 0.,
        c: 0.,
        d: 1.,
        e: 0.,
        f: 0.,
    };

    /// `self` applied first, then `other`.
    fn then(self, other: Affine) -> Affine {
        Affine {
            a: self.a * other.a + self.b * other.c,
            b: self.a * other.b + self.b * other.d,
            c: self.c * other.a + self.d * other.c,
            d: self.c * other.b + self.d * other.d,
            e: self.e * other.a + self.f * other.c + other.e,
            f: self.e * other.b + self.f * other.d + other.f,
        }
    }

    fn apply(self, p: [f32; 2]) -> [f32; 2] {
        [
            self.a * p[0] + self.c * p[1] + self.e,
            self.b * p[0] + self.d * p[1] + self.f,
        ]
    }

    /// Uniform-ish scale factor, for stroke widths.
    pub(super) fn scale(self) -> f32 {
        ((self.a * self.a + self.b * self.b).sqrt() + (self.c * self.c + self.d * self.d).sqrt()) / 2.
    }
}

#[derive(Clone, Copy)]
struct Style {
    fill: Option<[u8; 4]>,
    stroke: Option<([u8; 4], f32)>,
    transform: Affine,
}

impl Style {
    const ROOT: Style = Style {
        fill: Some([0, 0, 0, 255]),
        stroke: None,
        transform: Affine::IDENTITY,
    };
}

pub(super) fn parse(text: &str) -> Result<Artwork, String> {
    let mut items = Vec::new();
    let mut stack = vec![Style::ROOT];
    let mut size: Option<(f32, f32)> = None;
    let mut pos = 0usize;
    let bytes = text.as_bytes();

    while let Some(open) = text[pos..].find('<').map(|i| i + pos) {
        let close = match text[open..].find('>') {
            Some(i) => open + i,
            None => break,
        };
        let raw = &text[open + 1..close];
        pos = close + 1;
        let raw = raw.trim();
        if raw.is_empty() || raw.starts_with('!') || raw.starts_with('?') {
            continue;
        }
        let body = raw.strip_prefix('/');
        let closing = body.is_some();
        let raw = body.unwrap_or(raw);
        let raw = raw.strip_suffix('/').unwrap_or(raw);
        let mut fields = raw.split_whitespace();
        let name = match fields.next() {
            Some(name) => name.to_ascii_lowercase(),
            None => continue,
        };
        if closing {
            if name == "g" || name == "svg" || name == "symbol" {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            continue;
        }
        let attrs = attributes(raw);
        let parent = *stack.last().unwrap_or(&Style::ROOT);
        let width = attrs
            .get("stroke-width")
            .and_then(|v| number(v))
            .or(parent.stroke.map(|(_, w)| w));
        let style = Style {
            // `fill="none"` means no fill; a missing attribute inherits.
            fill: match attrs.get("fill") {
                Some(v) => color(v),
                None => parent.fill,
            },
            stroke: match attrs.get("stroke") {
                Some(v) => color(v).map(|c| (c, width.unwrap_or(1.))),
                None => parent.stroke.map(|(c, _)| (c, width.unwrap_or(1.))),
            },
            transform: parent.transform.then(attrs.get("transform").map(|v| transform(v)).unwrap_or(Affine::IDENTITY)),
        };
        let style = apply_opacity(style, &attrs);

        match name.as_str() {
            "svg" => {
                let w = attrs.get("width").and_then(|v| number(v));
                let h = attrs.get("height").and_then(|v| number(v));
                let view = attrs
                    .get("viewBox")
                    .or_else(|| attrs.get("viewbox"))
                    .map(|v| view_box(v));
                size = match (view, w, h) {
                    (Some((_, _, vw, vh)), _, _) => Some((vw, vh)),
                    (None, Some(w), Some(h)) => Some((w, h)),
                    _ => size,
                };
                stack.push(style);
            }
            "g" | "symbol" => stack.push(style),
            "defs" | "clipPath" | "mask" | "pattern" | "marker" | "symbol" => stack.push(style),
            "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" => {
                let mut ops = element_ops(&name, &attrs);
                if let Some(ops) = ops.as_mut() {
                    // Element and ancestor `transform=` attributes are baked into
                    // the outline: an item carries no transform of its own.
                    transform_item_ops(ops, style.transform);
                }
                if let Some(ops) = ops {
                    if style.fill.is_some() || style.stroke.is_some() {
                        items.push(Item {
                            ops,
                            fill: style.fill,
                            stroke: style
                                .stroke
                                .map(|(c, w)| (c, (w * style.transform.scale()).max(0.01))),
                        });
                    }
                }
            }
            _ => {}
        }
        if raw.ends_with('/') {
            if matches!(name.as_str(), "g" | "svg" | "symbol") {
                stack.pop();
            }
        }
        let _ = bytes;
    }

    if items.is_empty() {
        return Err("the SVG has no path, rect, circle, ellipse, line, polyline or polygon to draw".into());
    }
    let (width, height) = size.unwrap_or_else(|| {
        let mut w: f32 = 0.;
        let mut h: f32 = 0.;
        for item in &items {
            for op in &item.ops {
                for p in op_points(op) {
                    w = w.max(p[0]);
                    h = h.max(p[1]);
                }
            }
        }
        (w.max(1.), h.max(1.))
    });
    if !(width > 0.) || !(height > 0.) || !width.is_finite() || !height.is_finite() {
        return Err("the SVG has no usable width and height".into());
    }
    Ok(Artwork {
        width,
        height,
        items,
    })
}

fn apply_opacity(mut style: Style, attrs: &std::collections::BTreeMap<String, String>) -> Style {
    let alpha = |key: &str| {
        attrs
            .get(key)
            .and_then(|v| number(v))
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0., 1.))
            .unwrap_or(1.)
    };
    let group = alpha("opacity");
    let fill = alpha("fill-opacity") * group;
    let stroke = alpha("stroke-opacity") * group;
    if let Some(c) = style.fill.as_mut() {
        c[3] = (c[3] as f32 * fill).round() as u8;
    }
    if let Some((c, _)) = style.stroke.as_mut() {
        c[3] = (c[3] as f32 * stroke).round() as u8;
    }
    style
}

fn attributes(tag: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let bytes = tag.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i] != b'=' && !(bytes[i] as char).is_whitespace() {
            i += 1;
        }
        let name = tag[start..i].to_ascii_lowercase();
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            if name.is_empty() {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        let value = if quote == b'"' || quote == b'\'' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let value = tag[start..i].to_string();
            i += 1;
            value
        } else {
            let start = i;
            while i < bytes.len() && !(bytes[i] as char).is_whitespace() {
                i += 1;
            }
            tag[start..i].to_string()
        };
        if !name.is_empty() {
            out.insert(name, value);
        }
    }
    out
}

fn number(text: &str) -> Option<f32> {
    let trimmed = text.trim();
    let trimmed = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("pt"))
        .unwrap_or(trimmed);
    trimmed.parse::<f32>().ok()
}

fn view_box(text: &str) -> (f32, f32, f32, f32) {
    let mut it = numbers(text).into_iter();
    let x = it.next().unwrap_or(0.);
    let y = it.next().unwrap_or(0.);
    let w = it.next().unwrap_or(0.);
    let h = it.next().unwrap_or(0.);
    (x, y, w, h)
}

/// Every number in a string, in order.
fn numbers(text: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' {
            let start = i;
            if c == '-' || c == '+' {
                i += 1;
            }
            let mut seen_dot = false;
            while i < bytes.len() {
                let c = bytes[i] as char;
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == '.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else if (c == 'e' || c == 'E') && i + 1 < bytes.len() {
                    i += 1;
                    if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            if let Ok(v) = text[start..i].parse::<f32>() {
                out.push(v);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn color(text: &str) -> Option<[u8; 4]> {
    let text = text.trim().to_ascii_lowercase();
    let text = text
        .split(';')
        .find(|part| !part.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string();
    let named = match text.as_str() {
        "none" | "transparent" => return None,
        "black" => Some([0, 0, 0, 255]),
        "white" => Some([255, 255, 255, 255]),
        "red" => Some([255, 0, 0, 255]),
        "green" => Some([0, 128, 0, 255]),
        "blue" => Some([0, 0, 255, 255]),
        "yellow" => Some([255, 255, 0, 255]),
        "orange" => Some([255, 165, 0, 255]),
        "gray" | "grey" => Some([128, 128, 128, 255]),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    if let Some(hex) = text.strip_prefix('#') {
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<Vec<u8>>>()?;
        return match digits.len() {
            3 => Some([digits[0] * 17, digits[1] * 17, digits[2] * 17, 255]),
            4 => Some([
                digits[0] * 17,
                digits[1] * 17,
                digits[2] * 17,
                digits[3] * 17,
            ]),
            6 => Some([
                digits[0] * 16 + digits[1],
                digits[2] * 16 + digits[3],
                digits[4] * 16 + digits[5],
                255,
            ]),
            8 => Some([
                digits[0] * 16 + digits[1],
                digits[2] * 16 + digits[3],
                digits[4] * 16 + digits[5],
                digits[6] * 16 + digits[7],
            ]),
            _ => None,
        };
    }
    if let Some(inner) = text.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let values = numbers(inner);
        if values.len() >= 3 {
            let alpha = values.get(3).copied().unwrap_or(1.);
            return Some([
                values[0].clamp(0., 255.) as u8,
                values[1].clamp(0., 255.) as u8,
                values[2].clamp(0., 255.) as u8,
                (alpha.clamp(0., 1.) * 255.) as u8,
            ]);
        }
    }
    None
}

fn transform(text: &str) -> Affine {
    let mut out = Affine::IDENTITY;
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && !(bytes[i] as char).is_ascii_alphabetic() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && (bytes[i] as char).is_ascii_alphabetic() {
            i += 1;
        }
        if start == i {
            break;
        }
        let name = &lower[start..i];
        while i < bytes.len() && bytes[i] != b'(' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let inner_start = i + 1;
        while i < bytes.len() && bytes[i] != b')' {
            i += 1;
        }
        let inner = &lower[inner_start..i.min(lower.len())];
        i += 1;
        let v = numbers(inner);
        let step = match name {
            "translate" => Affine {
                e: v.first().copied().unwrap_or(0.),
                f: v.get(1).copied().unwrap_or(0.),
                ..Affine::IDENTITY
            },
            "scale" => Affine {
                a: v.first().copied().unwrap_or(1.),
                d: v.get(1).copied().unwrap_or_else(|| v.first().copied().unwrap_or(1.)),
                ..Affine::IDENTITY
            },
            "rotate" => {
                let angle = v.first().copied().unwrap_or(0.).to_radians();
                let (sin, cos) = angle.sin_cos();
                let rotate = Affine {
                    a: cos,
                    b: sin,
                    c: -sin,
                    d: cos,
                    ..Affine::IDENTITY
                };
                match (v.get(1), v.get(2)) {
                    (Some(cx), Some(cy)) => Affine {
                        e: *cx,
                        f: *cy,
                        ..Affine::IDENTITY
                    }
                    .then(rotate)
                    .then(Affine {
                        e: -cx,
                        f: -cy,
                        ..Affine::IDENTITY
                    }),
                    _ => rotate,
                }
            }
            "matrix" => {
                if v.len() < 6 {
                    Affine::IDENTITY
                } else {
                    Affine {
                        a: v[0],
                        b: v[1],
                        c: v[2],
                        d: v[3],
                        e: v[4],
                        f: v[5],
                    }
                }
            }
            "skewx" => Affine {
                c: v.first().copied().unwrap_or(0.).to_radians().tan(),
                ..Affine::IDENTITY
            },
            "skewy" => Affine {
                b: v.first().copied().unwrap_or(0.).to_radians().tan(),
                ..Affine::IDENTITY
            },
            _ => Affine::IDENTITY,
        };
        out = out.then(step);
    }
    out
}

fn op_points(op: &Op) -> Vec<[f32; 2]> {
    match op {
        Op::Move(p) | Op::Line(p) => vec![*p],
        Op::Quad(p) => vec![[p[0], p[1]], [p[2], p[3]]],
        Op::Cubic(p) => vec![[p[0], p[1]], [p[2], p[3]], [p[4], p[5]]],
        Op::Close => Vec::new(),
    }
}

fn map_op(op: &Op, transform: Affine) -> Op {
    match op {
        Op::Move(p) => Op::Move(transform.apply(*p)),
        Op::Line(p) => Op::Line(transform.apply(*p)),
        Op::Quad(p) => {
            let a = transform.apply([p[0], p[1]]);
            let b = transform.apply([p[2], p[3]]);
            Op::Quad([a[0], a[1], b[0], b[1]])
        }
        Op::Cubic(p) => {
            let a = transform.apply([p[0], p[1]]);
            let b = transform.apply([p[2], p[3]]);
            let c = transform.apply([p[4], p[5]]);
            Op::Cubic([a[0], a[1], b[0], b[1], c[0], c[1]])
        }
        Op::Close => Op::Close,
    }
}

fn element_ops(name: &str, attrs: &std::collections::BTreeMap<String, String>) -> Option<Vec<Op>> {
    let attr = |key: &str| attrs.get(key).and_then(|v| number(v)).unwrap_or(0.);
    let mut ops = match name {
        "path" => parse_path(attrs.get("d")?)?,
        "rect" => {
            let (x, y, w, h) = (attr("x"), attr("y"), attr("width"), attr("height"));
            if w <= 0. || h <= 0. {
                return None;
            }
            let r = attrs
                .get("rx")
                .and_then(|v| number(v))
                .or_else(|| attrs.get("ry").and_then(|v| number(v)))
                .unwrap_or(0.)
                .min(w / 2.)
                .min(h / 2.);
            rounded_rect(x, y, w, h, r)
        }
        "circle" => {
            let r = attr("r");
            if r <= 0. {
                return None;
            }
            ellipse_ops(attr("cx"), attr("cy"), r, r)
        }
        "ellipse" => {
            let (rx, ry) = (attr("rx"), attr("ry"));
            if rx <= 0. || ry <= 0. {
                return None;
            }
            ellipse_ops(attr("cx"), attr("cy"), rx, ry)
        }
        "line" => vec![
            Op::Move([attr("x1"), attr("y1")]),
            Op::Line([attr("x2"), attr("y2")]),
        ],
        "polyline" | "polygon" => {
            let v = numbers(attrs.get("points")?);
            if v.len() < 4 {
                return None;
            }
            let mut ops = Vec::with_capacity(v.len() / 2 + 1);
            for (index, pair) in v.chunks_exact(2).enumerate() {
                let p = [pair[0], pair[1]];
                ops.push(if index == 0 { Op::Move(p) } else { Op::Line(p) });
            }
            if name == "polygon" {
                ops.push(Op::Close);
            }
            ops
        }
        _ => return None,
    };
    ops.retain(|op| match op {
        Op::Move(p) | Op::Line(p) => p[0].is_finite() && p[1].is_finite(),
        Op::Quad(p) => p.iter().all(|v| v.is_finite()),
        Op::Cubic(p) => p.iter().all(|v| v.is_finite()),
        Op::Close => true,
    });
    if ops.len() < 2 {
        return None;
    }
    Some(ops)
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Op> {
    if r <= 0. {
        return vec![
            Op::Move([x, y]),
            Op::Line([x + w, y]),
            Op::Line([x + w, y + h]),
            Op::Line([x, y + h]),
            Op::Close,
        ];
    }
    let k = 0.552_284_8 * r;
    vec![
        Op::Move([x + r, y]),
        Op::Line([x + w - r, y]),
        Op::Cubic([x + w - r + k, y, x + w, y + r - k, x + w, y + r]),
        Op::Line([x + w, y + h - r]),
        Op::Cubic([x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h]),
        Op::Line([x + r, y + h]),
        Op::Cubic([x + r - k, y + h, x, y + h - r + k, x, y + h - r]),
        Op::Line([x, y + r]),
        Op::Cubic([x, y + r - k, x + r - k, y, x + r, y]),
        Op::Close,
    ]
}

fn ellipse_ops(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Op> {
    let (kx, ky) = (0.552_284_8 * rx, 0.552_284_8 * ry);
    vec![
        Op::Move([cx + rx, cy]),
        Op::Cubic([cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry]),
        Op::Cubic([cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy]),
        Op::Cubic([cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry]),
        Op::Cubic([cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy]),
        Op::Close,
    ]
}

/// The `d` attribute, as path operations. Arcs are converted to cubics.
pub(super) fn parse_path(d: &str) -> Option<Vec<Op>> {
    let bytes = d.as_bytes();
    let mut i = 0usize;
    let mut ops = Vec::new();
    let mut cursor = [0f32; 2];
    let mut start = [0f32; 2];
    let mut last_cubic: Option<[f32; 2]> = None;
    let mut last_quad: Option<[f32; 2]> = None;
    let mut command = 'M';

    let read = |i: &mut usize| -> Option<f32> {
        while *i < bytes.len() {
            let c = bytes[*i] as char;
            if c.is_whitespace() || c == ',' {
                *i += 1;
            } else {
                break;
            }
        }
        let begin = *i;
        if *i < bytes.len() && (bytes[*i] == b'-' || bytes[*i] == b'+') {
            *i += 1;
        }
        let mut dot = false;
        while *i < bytes.len() {
            let c = bytes[*i] as char;
            if c.is_ascii_digit() {
                *i += 1;
            } else if c == '.' && !dot {
                dot = true;
                *i += 1;
            } else if (c == 'e' || c == 'E') && *i + 1 < bytes.len() {
                *i += 1;
                if *i < bytes.len() && (bytes[*i] == b'-' || bytes[*i] == b'+') {
                    *i += 1;
                }
            } else {
                break;
            }
        }
        if begin == *i {
            return None;
        }
        d.get(begin..*i)?.parse::<f32>().ok()
    };

    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_whitespace() || c == ',' {
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() {
            command = c;
            i += 1;
        } else if !matches!(command, 'M' | 'm' | 'L' | 'l' | 'H' | 'h' | 'V' | 'v' | 'C' | 'c' | 'S' | 's' | 'Q' | 'q' | 'T' | 't') {
            return None;
        }
        let rel = command.is_ascii_lowercase();
        let base = if rel { cursor } else { [0., 0.] };
        match command.to_ascii_uppercase() {
            'M' => {
                let x = read(&mut i)?;
                let y = read(&mut i)?;
                cursor = [base[0] + x, base[1] + y];
                start = cursor;
                ops.push(Op::Move(cursor));
                last_cubic = None;
                last_quad = None;
                // Following pairs are implicit line-tos.
                command = if rel { 'l' } else { 'L' };
            }
            'L' => {
                let x = read(&mut i)?;
                let y = read(&mut i)?;
                cursor = [base[0] + x, base[1] + y];
                ops.push(Op::Line(cursor));
                last_cubic = None;
                last_quad = None;
            }
            'H' => {
                let x = read(&mut i)?;
                cursor = [if rel { cursor[0] + x } else { x }, cursor[1]];
                ops.push(Op::Line(cursor));
                last_cubic = None;
                last_quad = None;
            }
            'V' => {
                let y = read(&mut i)?;
                cursor = [cursor[0], if rel { cursor[1] + y } else { y }];
                ops.push(Op::Line(cursor));
                last_cubic = None;
                last_quad = None;
            }
            'C' => {
                let mut v = [0f32; 6];
                for slot in v.iter_mut() {
                    *slot = read(&mut i)?;
                }
                let p1 = [base[0] + v[0], base[1] + v[1]];
                let p2 = [base[0] + v[2], base[1] + v[3]];
                let p3 = [base[0] + v[4], base[1] + v[5]];
                ops.push(Op::Cubic([p1[0], p1[1], p2[0], p2[1], p3[0], p3[1]]));
                last_cubic = Some(p2);
                last_quad = None;
                cursor = p3;
            }
            'S' => {
                let mut v = [0f32; 4];
                for slot in v.iter_mut() {
                    *slot = read(&mut i)?;
                }
                let p1 = match last_cubic {
                    Some(prev) => [2. * cursor[0] - prev[0], 2. * cursor[1] - prev[1]],
                    None => cursor,
                };
                let p2 = [base[0] + v[0], base[1] + v[1]];
                let p3 = [base[0] + v[2], base[1] + v[3]];
                ops.push(Op::Cubic([p1[0], p1[1], p2[0], p2[1], p3[0], p3[1]]));
                last_cubic = Some(p2);
                last_quad = None;
                cursor = p3;
            }
            'Q' => {
                let mut v = [0f32; 4];
                for slot in v.iter_mut() {
                    *slot = read(&mut i)?;
                }
                let p1 = [base[0] + v[0], base[1] + v[1]];
                let p2 = [base[0] + v[2], base[1] + v[3]];
                ops.push(Op::Quad([p1[0], p1[1], p2[0], p2[1]]));
                last_quad = Some(p1);
                last_cubic = None;
                cursor = p2;
            }
            'T' => {
                let x = read(&mut i)?;
                let y = read(&mut i)?;
                let p1 = match last_quad {
                    Some(prev) => [2. * cursor[0] - prev[0], 2. * cursor[1] - prev[1]],
                    None => cursor,
                };
                let p2 = [base[0] + x, base[1] + y];
                ops.push(Op::Quad([p1[0], p1[1], p2[0], p2[1]]));
                last_quad = Some(p1);
                last_cubic = None;
                cursor = p2;
            }
            'A' => {
                let rx = read(&mut i)?.abs();
                let ry = read(&mut i)?.abs();
                let rotation = read(&mut i)?;
                let large = read(&mut i)? != 0.;
                let sweep = read(&mut i)? != 0.;
                let x = read(&mut i)?;
                let y = read(&mut i)?;
                let end = [base[0] + x, base[1] + y];
                arc_to_cubics(&mut ops, cursor, end, rx, ry, rotation, large, sweep);
                cursor = end;
                last_cubic = None;
                last_quad = None;
            }
            'Z' => {
                ops.push(Op::Close);
                cursor = start;
                last_cubic = None;
                last_quad = None;
            }
            _ => return None,
        }
        if ops.len() > 8192 {
            return None;
        }
    }
    if ops.len() < 2 {
        return None;
    }
    Some(ops)
}

/// Endpoint-parameterised elliptical arc, as up to four cubics.
fn arc_to_cubics(
    ops: &mut Vec<Op>,
    from: [f32; 2],
    to: [f32; 2],
    rx: f32,
    ry: f32,
    rotation: f32,
    large: bool,
    sweep: bool,
) {
    if rx <= 0. || ry <= 0. || (from[0] == to[0] && from[1] == to[1]) {
        ops.push(Op::Line(to));
        return;
    }
    let phi = rotation.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx2 = (from[0] - to[0]) / 2.;
    let dy2 = (from[1] - to[1]) / 2.;
    let x1 = cos_phi * dx2 + sin_phi * dy2;
    let y1 = -sin_phi * dx2 + cos_phi * dy2;
    let (mut rx, mut ry) = (rx, ry);
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1. {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let sign = if large == sweep { -1. } else { 1. };
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let coef = if den == 0. { 0. } else { sign * (num / den).sqrt() };
    let cx1 = coef * rx * y1 / ry;
    let cy1 = -coef * ry * x1 / rx;
    let cx = cos_phi * cx1 - sin_phi * cy1 + (from[0] + to[0]) / 2.;
    let cy = sin_phi * cx1 + cos_phi * cy1 + (from[1] + to[1]) / 2.;

    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt();
        let mut a = if len == 0. { 0. } else { (dot / len).clamp(-1., 1.).acos() };
        if ux * vy - uy * vx < 0. {
            a = -a;
        }
        a
    };
    let theta1 = angle(1., 0., (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut delta = angle(
        (x1 - cx1) / rx,
        (y1 - cy1) / ry,
        (-x1 - cx1) / rx,
        (-y1 - cy1) / ry,
    );
    if !sweep && delta > 0. {
        delta -= std::f32::consts::TAU;
    } else if sweep && delta < 0. {
        delta += std::f32::consts::TAU;
    }
    let segments = ((delta.abs() / (std::f32::consts::FRAC_PI_2)).ceil() as usize).clamp(1, 4);
    let step = delta / segments as f32;
    let k = 4. / 3. * (step / 4.).tan();
    let mut theta = theta1;
    let point = |theta: f32| -> [f32; 2] {
        let (s, c) = theta.sin_cos();
        [
            cx + rx * c * cos_phi - ry * s * sin_phi,
            cy + rx * c * sin_phi + ry * s * cos_phi,
        ]
    };
    let tangent = |theta: f32| -> [f32; 2] {
        let (s, c) = theta.sin_cos();
        [
            -rx * s * cos_phi - ry * c * sin_phi,
            -rx * s * sin_phi + ry * c * cos_phi,
        ]
    };
    for _ in 0..segments {
        let next = theta + step;
        let p0 = point(theta);
        let p3 = if (next - (theta1 + delta)).abs() < 1e-5 {
            to
        } else {
            point(next)
        };
        let t0 = tangent(theta);
        let t1 = tangent(next);
        let c1 = [p0[0] + k * t0[0], p0[1] + k * t0[1]];
        let c2 = [p3[0] - k * t1[0], p3[1] - k * t1[1]];
        ops.push(Op::Cubic([c1[0], c1[1], c2[0], c2[1], p3[0], p3[1]]));
        theta = next;
    }
}

/// The transform that places artwork of `width` by `height` into `fit`
/// (`[x, y, w, h]`), keeping its aspect ratio and centring it. Without a fit
/// the artwork keeps its own units at the origin.
pub(super) fn fit_transform(width: f32, height: f32, fit: Option<[f32; 4]>) -> Affine {
    let Some([x, y, w, h]) = fit else {
        return Affine::IDENTITY;
    };
    if !(width > 0.) || !(height > 0.) || !(w > 0.) || !(h > 0.) {
        return Affine::IDENTITY;
    }
    let scale = (w / width).min(h / height);
    let dx = x + (w - width * scale) / 2.;
    let dy = y + (h - height * scale) / 2.;
    Affine {
        a: scale,
        b: 0.,
        c: 0.,
        d: scale,
        e: dx,
        f: dy,
    }
}

/// Apply a transform to every operation of an item.
pub(super) fn transform_item(item: &mut Item, transform: Affine) {
    transform_item_ops(&mut item.ops, transform);
}

/// Apply a transform to a list of operations.
fn transform_item_ops(ops: &mut Vec<Op>, transform: Affine) {
    if transform.is_identity() {
        return;
    }
    for op in ops.iter_mut() {
        *op = map_op(op, transform);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_shapes_transforms_and_colors() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50">
            <rect x="10" y="10" width="30" height="20" fill="#ff0000"/>
            <g transform="translate(5,5)" fill="rgb(0,128,255)" opacity="0.5">
                <circle cx="50" cy="25" r="10"/>
                <path d="M 0 0 L 10 0 L 10 10 Z" stroke="#00ff00" stroke-width="2" fill="none"/>
            </g>
        </svg>"##;
        let art = parse(svg).expect("parses");
        assert_eq!((art.width, art.height), (100., 50.));
        assert_eq!(art.items.len(), 3);
        assert_eq!(art.items[0].fill, Some([255, 0, 0, 255]));
        assert_eq!(art.items[1].fill, Some([0, 128, 255, 128]));
        assert_eq!(art.items[2].stroke, Some(([0, 255, 0, 255], 2.)));
        // The circle is moved by the group transform.
        match &art.items[1].ops[0] {
            Op::Move(p) => {
                assert!((p[0] - 65.).abs() < 0.01, "{p:?}");
                assert!((p[1] - 30.).abs() < 0.01, "{p:?}");
            }
            other => panic!("expected a move, got {other:?}"),
        }
    }

    #[test]
    fn reads_arcs_and_rounded_rects() {
        let ops = parse_path("M 0 0 A 10 10 0 0 1 20 0").expect("arc parses");
        let cubics = ops
            .iter()
            .filter(|op| matches!(op, Op::Cubic(_)))
            .count();
        assert!(cubics >= 1, "{ops:?}");
        let rect = rounded_rect(0., 0., 20., 10., 3.);
        assert!(rect.iter().filter(|op| matches!(op, Op::Cubic(_))).count() == 4);
    }

    #[test]
    fn rejects_artwork_with_nothing_to_draw() {
        assert!(parse("<svg><text>hi</text></svg>").is_err());
    }
}

//! Recebe a descrição da libcdr (uma lista de propriedades por comando) e monta o `cdr::Drawing`. Interno do cdr.rs.
//! Os textos são diagramados com as fontes do Windows (DirectWrite) e viram curvas: a aparência fica exata no PDF e no SVG
//! mesmo em outro computador. Sem suporte: preenchimento com bitmap ou textura (fica a cor base), sombras e efeitos.
use crate::{canvas, cdr::*, fonts, text::{hs, lower}};
use std::{cell::RefCell, collections::HashMap, f64::consts::PI, ffi::{c_char, c_int, c_ulong, c_void, CStr}, panic::{catch_unwind, AssertUnwindSafe}, rc::Rc};
use windows::{core::implement, Win32::{Foundation::E_FAIL, Graphics::{Direct2D::Common::*, DirectWrite::*, Imaging::*}}};
use windows_numerics::Vector2;

// ---------- propriedades (RVNGPropertyList) ----------
#[derive(Debug, Clone, Default)]
pub(crate) struct Prop { pub text: String, pub num: f64, pub unit: c_int }
// RVNGUnit: 0 = polegada, 1 = %, 2 = ponto, 3 = twip, 4 = genérica
const PERCENT: c_int = 1;
const POINT: c_int = 2;
const TWIP: c_int = 3;
#[derive(Debug, Clone, Default)]
pub(crate) struct Props { pub own: HashMap<String, Prop>, pub lists: HashMap<String, Vec<HashMap<String, Prop>>> }

/// Comprimento em pontos.
fn pt(p: &Prop) -> f64 { match p.unit { POINT => p.num, TWIP => p.num / 20.0, _ => p.num * 72.0 } }
fn len(m: &HashMap<String, Prop>, k: &str) -> Option<f64> { m.get(k).map(pt) }
fn num(m: &HashMap<String, Prop>, k: &str, d: f64) -> f64 { m.get(k).map_or(d, |p| p.num) }
fn flag(m: &HashMap<String, Prop>, k: &str, d: bool) -> bool { m.get(k).map_or(d, |p| p.num as i32 != 0) }
fn word<'a>(m: &'a HashMap<String, Prop>, k: &str, d: &'a str) -> &'a str { m.get(k).map_or(d, |p| &p.text) }
fn color(m: &HashMap<String, Prop>, k: &str) -> u32 { word(m, k, "").strip_prefix('#').filter(|s| s.len() == 6).and_then(|s| u32::from_str_radix(s, 16).ok()).unwrap_or(0) }

// ---------- texto ----------
#[derive(Clone)]
struct Face { face: IDWriteFontFace, em: f64, ascent: f64, line: f64 }
/// "Arial Bold Italic": a família instalada "Arial" com o estilo das palavras finais.
fn open_face(name: &str) -> windows::core::Result<Face> {
    unsafe {
        let mut coll = None;
        fonts::dwrite()?.GetSystemFontCollection(&mut coll, false)?;
        let coll = coll.ok_or(E_FAIL)?;
        let (mut name, mut weight, mut style) = (name, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL);
        for _ in 0..4 {
            let (mut i, mut ok) = (0, Default::default());
            coll.FindFamilyName(&hs(name), &mut i, &mut ok)?;
            if ok.as_bool() {
                let face = coll.GetFontFamily(i)?.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, style)?.CreateFontFace()?;
                let mut m = DWRITE_FONT_METRICS::default();
                face.GetMetrics(&mut m);
                let em = if m.designUnitsPerEm > 0 { m.designUnitsPerEm as f64 } else { 2048.0 };
                return Ok(Face { face, em, ascent: m.ascent as f64 / em, line: (m.ascent as f64 + m.descent as f64 + m.lineGap as f64) / em });
            }
            let Some((base, last)) = name.rsplit_once(' ') else { break };
            match lower(last).as_str() {
                "bold" | "black" | "heavy" => weight = DWRITE_FONT_WEIGHT_BOLD,
                "italic" | "oblique" => style = DWRITE_FONT_STYLE_ITALIC,
                "regular" | "normal" | "medium" | "light" => {}
                _ => break,
            }
            name = base;
        }
        Err(E_FAIL.into())
    }
}

/// Contornos das letras (y para baixo).
#[implement(ID2D1SimplifiedGeometrySink)]
struct Outline { out: Rc<RefCell<Vec<Seg>>>, x: f64, y: f64 }
impl Outline {
    fn at(&self, p: &Vector2) -> Pt { Pt { x: self.x + p.X as f64, y: self.y + p.Y as f64 } }
}
impl ID2D1SimplifiedGeometrySink_Impl for Outline_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, p: &Vector2, _: D2D1_FIGURE_BEGIN) { self.out.borrow_mut().push(Seg::Move(self.at(p))); }
    fn AddLines(&self, p: *const Vector2, n: u32) { if n > 0 && !p.is_null() { self.out.borrow_mut().extend(unsafe { std::slice::from_raw_parts(p, n as usize) }.iter().map(|p| Seg::Line(self.at(p)))); } }
    fn AddBeziers(&self, b: *const D2D1_BEZIER_SEGMENT, n: u32) {
        if n > 0 && !b.is_null() { self.out.borrow_mut().extend(unsafe { std::slice::from_raw_parts(b, n as usize) }.iter().map(|b| Seg::Curve(self.at(&b.point1), self.at(&b.point2), self.at(&b.point3)))); }
    }
    fn EndFigure(&self, _: D2D1_FIGURE_END) { self.out.borrow_mut().push(Seg::Close); }
    fn Close(&self) -> windows::core::Result<()> { Ok(()) }
}

#[derive(Clone, PartialEq)]
struct Run { text: String, font: String, size: f64, rgb: u32 }
impl Default for Run { fn default() -> Self { Self { text: String::new(), font: "Arial".into(), size: 12.0, rgb: 0 } } }
#[derive(Default)]
struct Para { align: u8, lines: Vec<Vec<Run>> } // 0 esquerda, 1 centro, 2 direita

// ---------- coletor ----------
#[derive(Default)]
enum Target { #[default] None, Page, Master(String) }
#[derive(Default)]
pub(crate) struct Collector {
    pub drawing: Drawing,
    masters: HashMap<String, Page>, target: Target,
    style: Props, spans: HashMap<i32, Props>,
    paras: Vec<Para>, span: Run, in_text: bool, text: [f64; 4], // x, y, largura, altura
    faces: HashMap<String, Option<Face>>,
    incoming: Props, // propriedades do comando que está chegando
    failed: bool,
}
impl Collector {
    fn page(&mut self) -> Option<&mut Page> { match &self.target { Target::None => None, Target::Page => self.drawing.pages.last_mut(), Target::Master(n) => self.masters.get_mut(n) } }

    pub fn command(&mut self, cmd: c_int, p: Props) {
        let o = &p.own;
        match cmd {
            1 => {
                let items = o.get("librevenge:master-page-name").and_then(|n| self.masters.get(&n.text)).map(|m| m.items.clone()).unwrap_or_default();
                self.drawing.pages.push(Page { w: len(o, "svg:width").unwrap_or(612.0), h: len(o, "svg:height").unwrap_or(792.0), items });
                self.target = Target::Page;
            }
            2 | 4 => self.target = Target::None,
            3 => { let n = word(o, "librevenge:master-page-name", "").to_string(); self.masters.insert(n.clone(), Page::default()); self.target = Target::Master(n); }
            5 => self.style = p,
            6 => if let (Some(x), Some(y), Some(w), Some(h)) = (len(o, "svg:x"), len(o, "svg:y"), len(o, "svg:width"), len(o, "svg:height")) {
                let l = |x, y| Seg::Line(Pt { x, y });
                self.shape(vec![Seg::Move(Pt { x, y }), l(x + w, y), l(x + w, y + h), l(x, y + h), Seg::Close]);
            },
            7 => if let (Some(cx), Some(cy), Some(rx), Some(ry)) = (len(o, "svg:cx"), len(o, "svg:cy"), len(o, "svg:rx"), len(o, "svg:ry")) {
                let ((s, c), k) = ((-num(o, "librevenge:rotate", 0.0) * PI / 180.0).sin_cos(), 0.5522847498);
                let at = |x: f64, y: f64| Pt { x: cx + x * rx * c - y * ry * s, y: cy + x * rx * s + y * ry * c };
                self.shape(vec![Seg::Move(at(1.0, 0.0)), Seg::Curve(at(1.0, k), at(k, 1.0), at(0.0, 1.0)), Seg::Curve(at(-k, 1.0), at(-1.0, k), at(-1.0, 0.0)),
                    Seg::Curve(at(-1.0, -k), at(-k, -1.0), at(0.0, -1.0)), Seg::Curve(at(k, -1.0), at(1.0, -k), at(1.0, 0.0)), Seg::Close]);
            },
            8 | 9 => if let Some(v) = p.lists.get("svg:points").filter(|v| v.len() > 1) {
                let mut s: Vec<Seg> = vec![];
                for e in v { if let (Some(x), Some(y)) = (len(e, "svg:x"), len(e, "svg:y")) { s.push(if s.is_empty() { Seg::Move(Pt { x, y }) } else { Seg::Line(Pt { x, y }) }); } }
                if cmd == 8 { s.push(Seg::Close); }
                self.shape(s);
            },
            10 => if let Some(v) = p.lists.get("svg:d") { self.shape(path(v)); },
            11 => self.image(o),
            12 => { self.text = ["svg:x", "svg:y", "svg:width", "svg:height"].map(|k| len(o, k).unwrap_or(0.0)); self.paras.clear(); self.in_text = true; }
            13 => { if self.page().is_some() { self.layout(); } self.paras.clear(); self.in_text = false; }
            14 => self.paras.push(Para { align: match word(o, "fo:text-align", "left") { "center" => 1, "end" | "right" => 2, _ => 0 }, lines: vec![vec![]] }),
            15 => if let Some(id) = o.get("librevenge:span-id") { self.spans.insert(id.num as i32, p); },
            16 => {
                let o = o.get("librevenge:span-id").and_then(|id| self.spans.get(&(id.num as i32))).map_or(o, |s| &s.own);
                let mut r = Run { font: word(o, "style:font-name", "Arial").into(), rgb: color(o, "fo:color"), ..Default::default() };
                if let Some(s) = len(o, "fo:font-size") { r.size = s; }
                if word(o, "fo:font-weight", "") == "bold" && !r.font.contains("Bold") { r.font += " Bold"; }
                if word(o, "fo:font-style", "") == "italic" && !r.font.contains("Italic") { r.font += " Italic"; }
                self.span = r;
            }
            17 => if self.in_text {
                if self.paras.is_empty() { self.paras.push(Para { align: 0, lines: vec![vec![]] }); }
                let Some(line) = self.paras.last_mut().and_then(|p| p.lines.last_mut()) else { return };
                let t = word(o, "texto", "");
                match line.last_mut() {
                    Some(r) if (&r.font, r.size, r.rgb) == (&self.span.font, self.span.size, self.span.rgb) => r.text += t,
                    _ => line.push(Run { text: t.into(), ..self.span.clone() }),
                }
            },
            18 => if let Some(p) = self.paras.last_mut() { p.lines.push(vec![]); },
            _ => {}
        }
    }

    fn shape(&mut self, segs: Vec<Seg>) {
        if segs.is_empty() || self.page().is_none() { return; }
        let (o, opacity) = (&self.style.own, num(&self.style.own, "draw:opacity", 1.0));
        let solid = || Paint::Solid { rgb: color(o, "draw:fill-color"), opacity };
        let fill = match word(o, "draw:fill", "solid") {
            "solid" => solid(),
            "gradient" => gradient(&self.style, opacity),
            "bitmap" if o.contains_key("draw:fill-color") => solid(),
            _ => Paint::None,
        };
        let kind = word(o, "draw:stroke", "none");
        let stroke = (kind != "none").then(|| {
            let mut width = len(o, "svg:stroke-width").unwrap_or(1.0);
            if width <= 0.0 { width = 0.25; } // linha fina do CorelDRAW (hairline)
            let mut dash = vec![];
            if kind == "dash" {
                let size = |k| o.get(k).map_or(width, |p| if p.unit == PERCENT { p.num * width } else { pt(p) }).max(0.01);
                for _ in 0..(num(o, "draw:dots1", 1.0) as i32).clamp(1, 16) { dash.extend([size("draw:dots1-length"), size("draw:distance")]); }
            }
            Stroke { width, rgb: color(o, "svg:stroke-color"), opacity: num(o, "svg:stroke-opacity", 1.0), dash,
                cap: match word(o, "svg:stroke-linecap", "butt") { "round" => 1, "square" => 2, _ => 0 },
                join: match word(o, "svg:stroke-linejoin", "miter") { "round" => 1, "bevel" => 2, _ => 0 } }
        });
        if fill == Paint::None && stroke.is_none() { return; }
        let even_odd = word(o, "svg:fill-rule", "") != "nonzero";
        if let Some(p) = self.page() { p.items.push(Item::Path { segs, even_odd, fill, stroke }); }
    }

    fn image(&mut self, o: &HashMap<String, Prop>) {
        let (Some(b), Some(x), Some(y), Some(w), Some(h)) = (o.get("office:binary-data"), len(o, "svg:x"), len(o, "svg:y"), len(o, "svg:width"), len(o, "svg:height")) else { return };
        let Some(page) = self.page() else { return };
        let Ok((iw, ih, rgba)) = decode_rgba(&base64(&b.text)) else { return };
        let side = |k| if flag(o, k, false) { -1.0 } else { 1.0 };
        let (fx, fy, (s, c)) = (side("draw:mirror-horizontal"), side("draw:mirror-vertical"), (num(o, "librevenge:rotate", 0.0) * PI / 180.0).sin_cos());
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let at = |px: f64, py: f64| { let (dx, dy) = (px - cx, py - cy); Pt { x: cx + fx * (dx * c - dy * s), y: cy + fy * (dx * s + dy * c) } };
        page.items.push(Item::Image { w: iw, h: ih, rgba, tl: at(x, y), tr: at(x + w, y), bl: at(x, y + h) });
    }

    /// Fonte do CDR; se não estiver instalada, a mais comum.
    fn face(&mut self, name: &str) -> Option<Face> {
        self.faces.entry(name.into()).or_insert_with(|| [name, "Arial", "Segoe UI", "Tahoma", "Microsoft Sans Serif"].iter().find_map(|n| open_face(n).ok())).clone()
    }
    /// Diagrama o texto e converte as letras em curvas.
    fn layout(&mut self) {
        struct Glyphs { f: Face, ids: Vec<u16>, adv: Vec<f32>, size: f64, rgb: u32, width: f64 }
        let [tx, ty, tw, th] = self.text;
        let mut baseline = None;
        for para in std::mem::take(&mut self.paras) {
            for line in para.lines {
                let (mut runs, mut ascent, mut height) = (vec![], 0f64, 0f64);
                for r in line {
                    let Some(f) = self.face(&r.font).filter(|_| r.size > 0.0) else { continue };
                    (ascent, height) = (ascent.max(f.ascent * r.size), height.max(f.line * r.size));
                    let mut g = Glyphs { ids: vec![], adv: vec![], size: r.size, rgb: r.rgb, width: 0.0, f };
                    for c in r.text.chars() {
                        let tab = c == '\t';
                        let (cp, mut id, mut m) = (if tab { ' ' } else { c } as u32, 0u16, DWRITE_GLYPH_METRICS::default());
                        unsafe { let _ = g.f.face.GetGlyphIndices(&cp, 1, &mut id); let _ = g.f.face.GetDesignGlyphMetrics(&id, 1, &mut m, false); }
                        let adv = (m.advanceWidth as f64 / g.f.em * r.size) as f32 * if tab { 4.0 } else { 1.0 };
                        g.ids.push(id); g.adv.push(adv); g.width += adv as f64;
                    }
                    runs.push(g);
                }
                if height <= 0.0 { height = 12.0; }
                let base = match baseline { Some(b) => b + height, None if th > 0.5 => ty + ascent, None => ty }; // caixa de texto: topo; texto artístico: linha de base
                baseline = Some(base);
                let width: f64 = runs.iter().map(|g| g.width).sum();
                let mut x = match para.align { 1 => tx + (tw - width) / 2.0, 2 => tx + tw - width, _ => tx };
                for g in runs {
                    let segs = Rc::new(RefCell::new(vec![]));
                    if !g.ids.is_empty() {
                        let sink: ID2D1SimplifiedGeometrySink = Outline { out: segs.clone(), x, y: base }.into();
                        let _ = unsafe { g.f.face.GetGlyphRunOutline(g.size as f32, g.ids.as_ptr(), Some(g.adv.as_ptr()), None, g.ids.len() as u32, false, false, &sink) };
                    }
                    let segs = segs.take();
                    if let Some(p) = self.page().filter(|_| !segs.is_empty()) { p.items.push(Item::Path { segs, even_odd: false, fill: Paint::Solid { rgb: g.rgb, opacity: 1.0 }, stroke: None }); }
                    x += g.width;
                }
            }
        }
    }
}

fn path(v: &[HashMap<String, Prop>]) -> Vec<Seg> {
    let (mut s, mut cur, mut start) = (vec![], Pt::default(), Pt::default());
    for e in v {
        let to = Pt { x: len(e, "svg:x").unwrap_or(cur.x), y: len(e, "svg:y").unwrap_or(cur.y) };
        let at = |x, y| Some(Pt { x: len(e, x)?, y: len(e, y)? });
        match word(e, "librevenge:path-action", "") {
            "M" => { s.push(Seg::Move(to)); start = to; }
            "L" | "H" | "V" | "T" => s.push(Seg::Line(to)),
            "C" => { let (Some(a), Some(b)) = (at("svg:x1", "svg:y1"), at("svg:x2", "svg:y2")) else { continue }; s.push(Seg::Curve(a, b, to)); }
            "Q" | "S" => {
                let Some(q) = at("svg:x1", "svg:y1") else { continue };
                let two = |p: Pt| Pt { x: p.x + 2.0 * (q.x - p.x) / 3.0, y: p.y + 2.0 * (q.y - p.y) / 3.0 };
                s.push(Seg::Curve(two(cur), two(to), to));
            }
            "A" => { let Some(r) = at("svg:rx", "svg:ry") else { continue }; arc(&mut s, cur, r, num(e, "librevenge:rotate", 0.0), flag(e, "librevenge:large-arc", true), flag(e, "librevenge:sweep", true), to); }
            "Z" => { s.push(Seg::Close); cur = start; continue; }
            _ => continue,
        }
        cur = to;
    }
    s
}
/// Arco do SVG (raios, rotação, flags) em curvas de Bézier.
fn arc(s: &mut Vec<Seg>, p0: Pt, r: Pt, rot: f64, large: bool, sweep: bool, p1: Pt) {
    let (mut rx, mut ry) = (r.x, r.y);
    if rx <= 0.0 || ry <= 0.0 || p0 == p1 { return s.push(Seg::Line(p1)); }
    let (sp, cp) = (rot * PI / 180.0).sin_cos();
    let (dx, dy) = ((p0.x - p1.x) / 2.0, (p0.y - p1.y) / 2.0);
    let (x1, y1) = (cp * dx + sp * dy, cp * dy - sp * dx);
    let l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if l > 1.0 { rx *= l.sqrt(); ry *= l.sqrt(); }
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let k = ((rx * rx * ry * ry - den) / den).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cxp, cyp) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (cp * cxp - sp * cyp + (p0.x + p1.x) / 2.0, sp * cxp + cp * cyp + (p0.y + p1.y) / 2.0);
    let ang = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let (ux, uy) = ((x1 - cxp) / rx, (y1 - cyp) / ry);
    let (t1, mut dt) = (ang(1.0, 0.0, ux, uy), ang(ux, uy, (-x1 - cxp) / rx, (-y1 - cyp) / ry));
    if !sweep && dt > 0.0 { dt -= 2.0 * PI; } else if sweep && dt < 0.0 { dt += 2.0 * PI; }
    let n = (dt.abs() / (PI / 2.0)).ceil() as i32;
    let step = dt / n as f64;
    let a = 4.0 / 3.0 * (step / 4.0).tan();
    let pt = |t: f64, d: f64| { // ponto na elipse, deslocado `d` na direção da tangente
        let (ex, ey) = (rx * (t.cos() - d * t.sin()), ry * (t.sin() + d * t.cos()));
        Pt { x: cx + cp * ex - sp * ey, y: cy + sp * ex + cp * ey }
    };
    for i in 0..n {
        let ta = t1 + i as f64 * step;
        s.push(Seg::Curve(pt(ta, a), pt(ta + step, -a), if i == n - 1 { p1 } else { pt(ta + step, 0.0) }));
    }
}

fn gradient(st: &Props, opacity: f64) -> Paint {
    let o = &st.own;
    let style = word(o, "draw:style", "linear");
    let radial = matches!(style, "radial" | "rectangular" | "square" | "ellipsoid");
    let mut stops: Vec<Stop> = match st.lists.get("svg:linearGradient").or_else(|| st.lists.get("svg:radialGradient")).filter(|v| !v.is_empty()) {
        Some(v) => v.iter().map(|s| Stop { offset: num(s, "svg:offset", 0.0), rgb: color(s, "svg:stop-color"), opacity: num(s, "svg:stop-opacity", 1.0) }).collect(),
        None if o.contains_key("draw:start-color") && o.contains_key("draw:end-color") => {
            let a = |offset| Stop { offset, rgb: color(o, "draw:start-color"), opacity: num(o, "librevenge:start-opacity", 1.0) };
            let b = |offset| Stop { offset, rgb: color(o, "draw:end-color"), opacity: num(o, "librevenge:end-opacity", 1.0) };
            if radial { vec![b(0.0), a(1.0)] } else if style == "axial" { vec![b(0.0), a(0.5), b(1.0)] } else { vec![a(0.0), b(1.0)] }
        }
        None => return Paint::None,
    };
    for s in &mut stops { s.offset = s.offset.max(0.0).min(1.0); s.opacity *= opacity; } // max/min nesta ordem: NaN vira 0
    stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    if radial {
        let side = |a, b| num(o, a, num(o, b, 0.5));
        let r = num(o, "svg:r", o.get("draw:border").map_or(1.0, |b| 1.0 - b.num));
        return Paint::Radial { stops, center: Pt { x: side("svg:cx", "draw:cx"), y: side("svg:cy", "draw:cy") }, r: if r <= 0.0 { 0.01 } else { r } };
    }
    let a = (-num(o, "draw:angle", 0.0)).rem_euclid(360.0);
    // vertical (0,0)->(0,1) girado em volta do centro, como o librevenge faz no SVG
    let (s, c) = (a * PI / 180.0).sin_cos();
    let rot = |x: f64, y: f64| { let (dx, dy) = (x - 0.5, y - 0.5); Pt { x: 0.5 + dx * c - dy * s, y: 0.5 + dx * s + dy * c } };
    let (from, to) = if (a - 270.0).abs() < 1e-6 { (Pt::default(), Pt { x: 1.0, y: 0.0 }) } else { (rot(0.0, 0.0), rot(0.0, 1.0)) };
    Paint::Linear { stops, from, to }
}

fn base64(s: &str) -> Vec<u8> {
    let (mut out, mut val, mut bits) = (Vec::with_capacity(s.len() / 4 * 3), 0u32, 0);
    for c in s.bytes() {
        let d = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => continue };
        val = val << 6 | d as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((val >> bits) as u8); }
    }
    out
}
/// Imagem (BMP, PNG, JPG...) em RGBA com alfa direto, pelo WIC.
fn decode_rgba(data: &[u8]) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let f = canvas::wic()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(data)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (0, 0);
        c.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w as u64 * h as u64 > 100_000_000 { return Err(E_FAIL.into()); }
        let mut px = vec![0; w as usize * h as usize * 4];
        c.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
        Ok((w, h, px))
    }
}

// ---------- ponte (cdr_shim.cc) ----------
extern "C" { fn vizu_cdr_ler(data: *const u8, len: c_ulong, ctx: *mut c_void) -> c_int; }
/// Um pânico aqui não pode atravessar o C++: marca a falha e ignora o resto.
fn guarded(ctx: *mut c_void, f: impl FnOnce(&mut Collector)) {
    let c = unsafe { &mut *(ctx as *mut Collector) };
    if !c.failed && catch_unwind(AssertUnwindSafe(|| f(c))).is_err() { c.failed = true; }
}
#[no_mangle]
unsafe extern "C" fn vizu_cdr_prop(ctx: *mut c_void, group: *const c_char, i: c_ulong, name: *const c_char, text: *const c_char, len: c_ulong, num: f64, unit: c_int) {
    guarded(ctx, |c| {
        let s = |p| CStr::from_ptr(p).to_string_lossy().into_owned();
        let text = if text.is_null() || len == 0 { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(text as *const u8, len as usize)).into_owned() };
        let own = if group.is_null() { &mut c.incoming.own } else {
            let l = c.incoming.lists.entry(s(group)).or_default();
            while l.len() <= i as usize { l.push(HashMap::new()); }
            &mut l[i as usize]
        };
        own.insert(s(name), Prop { text, num, unit });
    });
}
#[no_mangle]
unsafe extern "C" fn vizu_cdr_comando(ctx: *mut c_void, cmd: c_int) { guarded(ctx, |c| { let p = std::mem::take(&mut c.incoming); c.command(cmd, p); }); }

pub(crate) enum Fail { NotCorel, Broken }
pub(crate) fn parse(data: &[u8]) -> Result<Drawing, Fail> {
    let mut c = Collector::default();
    match unsafe { vizu_cdr_ler(data.as_ptr(), c_ulong::try_from(data.len()).map_err(|_| Fail::Broken)?, &mut c as *mut _ as _) } {
        1 => Err(Fail::NotCorel),
        0 if !c.failed && !c.drawing.pages.is_empty() => Ok(c.drawing),
        _ => Err(Fail::Broken),
    }
}

//! PDF para PowerPoint (.pptx) com texto editável.
//!  1. O PDFium lê cada letra com posição, linha de base, tamanho, cor, fonte, negrito e itálico.
//!  2. As letras viram linhas e as linhas viram parágrafos.
//!  3. Os objetos de texto convertidos saem da página (inclusive de Form XObjects) e ela é desenhada sem eles: formas,
//!     tabelas, fotos e degradês ficam no fundo, sem letras duplicadas.
//!  4. O texto volta como caixas nativas do PowerPoint. Fundo de uma cor só vira a cor do slide.
//!
//! Texto girado, contornado, transparente ou sem Unicode fica no fundo. Página escaneada: camada de texto invisível ou OCR
//! do Windows, e cada linha só vira texto se o entorno for liso. Página que falha vira imagem; sem o motor, todas viram.
use crate::{convert, dib::Dib, error::{Error, Res}, ocr, ops::{self, Edit, Format}, pdfium::{Api, Doc, Engine, Matrix, PdfPage, RectF, H}, win::resource};
use std::{collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}, sync::Mutex};

#[derive(Debug, Clone, Default)]
pub struct Stats { pub pages: u32, pub editable: u32, pub images: u32, pub blocks: u32, pub kept_objects: u32, pub engine: bool, pub note: String }

// ---------- texto: letras, linhas, parágrafos (em pontos, origem em cima à esquerda) ----------
#[derive(Debug, Clone, PartialEq)]
struct FontStyle { family: String, bold: bool, italic: bool }
impl Default for FontStyle { fn default() -> Self { Self { family: "Arial".into(), bold: false, italic: false } } }

/// `code`: unidade UTF-16 ou caractere inteiro (o PDFium entrega emoji em duas metades). `generated`: espaço ou quebra que o PDFium deduziu.
#[derive(Debug, Clone, Default)]
struct Char { code: u32, x0: f32, y0: f32, x1: f32, y1: f32, baseline: f32, size: f32, color: u32, font: FontStyle, generated: bool }
fn blank(code: u32) -> bool { char::from_u32(code).is_some_and(char::is_whitespace) }
fn push_code(t: &mut Vec<u16>, code: u32) {
    match char::from_u32(code) { Some(c) => t.extend(c.encode_utf16(&mut [0; 2]).iter()), None => t.push(code as u16) }
}

#[derive(Debug, Clone)]
struct Run { text: Vec<u16>, font: FontStyle, size: f32, color: u32 }
#[derive(Debug, Clone)]
struct Line { runs: Vec<Run>, x0: f32, y0: f32, x1: f32, y1: f32, baseline: f32, size: f32, last_x1: f32 }
impl Default for Line { fn default() -> Self { Self { runs: vec![], x0: 1e30, y0: 1e30, x1: -1e30, y1: -1e30, baseline: 0.0, size: 0.0, last_x1: -1e30 } } }
impl Line {
    fn text(&self) -> String { String::from_utf16_lossy(&self.runs.iter().flat_map(|r| r.text.iter().copied()).collect::<Vec<_>>()) }
    fn space(&mut self) { if let Some(r) = self.runs.last_mut() { if r.text.last() != Some(&32) { r.text.push(32); } } }
    fn add(&mut self, c: &Char) {
        let same = |r: &&mut Run| r.font == c.font && (r.size - c.size).abs() < 0.25 && r.color == c.color;
        match self.runs.last_mut().filter(same) {
            Some(r) => push_code(&mut r.text, c.code),
            None => { let mut text = vec![]; push_code(&mut text, c.code); self.runs.push(Run { text, font: c.font.clone(), size: c.size, color: c.color }); }
        }
        (self.x0, self.y0) = (self.x0.min(c.x0), self.y0.min(c.y0));
        (self.x1, self.y1) = (self.x1.max(c.x1), self.y1.max(c.y1));
        (self.baseline, self.size, self.last_x1) = (c.baseline, self.size.max(c.size), c.x1);
    }
}
#[derive(Debug, Clone)]
struct Block { lines: Vec<Line> }
impl Block {
    fn min(&self, f: fn(&Line) -> f32) -> f32 { self.lines.iter().map(f).fold(1e30, f32::min) }
    fn max(&self, f: fn(&Line) -> f32) -> f32 { self.lines.iter().map(f).fold(-1e30, f32::max) }
    /// Distância média entre linhas de base (0 = uma linha só).
    fn pitch(&self) -> f32 {
        let n = self.lines.len();
        if n < 2 { 0.0 } else { (self.lines[n - 1].baseline - self.lines[0].baseline) / (n - 1) as f32 }
    }
}

/// Linha nova quando a linha de base muda, o texto volta para trás ou o espaço é grande demais (colunas e células viram
/// caixas separadas). Entra um espaço quando a distância passa de 25% do tamanho.
fn group_lines(chars: &[Char]) -> Vec<Line> {
    let mut lines = vec![];
    let mut cur = Line::default();
    for c in chars {
        let open = !cur.runs.is_empty();
        if c.generated {
            if matches!(c.code, 10 | 13) { lines.push(std::mem::take(&mut cur)); } else if open { cur.space(); }
            continue;
        }
        if open {
            let (size, gap) = (cur.size.max(c.size).max(1.0), c.x0 - cur.last_x1);
            if (c.baseline - cur.baseline).abs() > 0.35 * size || gap < -0.6 * size || gap > 2.2 * size { lines.push(std::mem::take(&mut cur)); }
            else if gap > 0.25 * size && c.code != 32 { cur.space(); }
        }
        if cur.runs.is_empty() && blank(c.code) { continue; }
        cur.add(c);
    }
    lines.push(cur);
    for l in &mut lines {
        if let Some(r) = l.runs.last_mut() { while r.text.last().is_some_and(|c| blank(*c as u32)) { r.text.pop(); } }
        l.runs.retain(|r| !r.text.is_empty());
    }
    lines.retain(|l| !l.runs.is_empty());
    lines
}
/// Junta linhas do mesmo parágrafo: mesma margem, tamanho parecido e espaçamento regular. Procura nos blocos recentes,
/// porque colunas e células aparecem intercaladas na ordem do PDF.
fn group_blocks(lines: Vec<Line>) -> Vec<Block> {
    let mut blocks: Vec<Block> = vec![];
    for line in lines {
        let home = blocks.iter_mut().rev().take(12).find(|b| {
            let prev = &b.lines[b.lines.len() - 1];
            let (size, pitch, bp) = (prev.size.max(line.size), line.baseline - prev.baseline, b.pitch());
            (line.x0 - prev.x0).abs() < 0.6 * size && (line.size - prev.size).abs() < 0.15 * size
                && pitch >= 0.9 * size && pitch <= 2.0 * size && (bp == 0.0 || (pitch - bp).abs() < 0.04 * size)
        });
        match home { Some(b) => b.lines.push(line), None => blocks.push(Block { lines: vec![line] }) }
    }
    blocks
}

// ---------- fontes ----------
fn has_any(s: &str, keys: &[&str]) -> bool { keys.iter().any(|k| s.contains(k)) }
/// "ABCDEF+TimesNewRomanPS-BoldItalicMT" -> Times New Roman, negrito, itálico.
fn parse_font(raw: &str, weight: i32, italic_angle: i32) -> FontStyle {
    let b = raw.as_bytes();
    let name = if b.len() > 7 && b[6] == b'+' && b[..6].iter().all(u8::is_ascii_uppercase) { &raw[7..] } else { raw };
    let (mut fam, style) = name.split_once(['-', ',']).unwrap_or((name, ""));
    if let Some(f) = ["PSMT", "PS", "MT", "Std", "LT"].iter().find_map(|s| fam.strip_suffix(s).filter(|f| !f.is_empty())) { fam = f; }
    let f: Vec<char> = fam.chars().collect();
    let mut words = String::new(); // TimesNewRoman -> Times New Roman; ABCSans -> ABC Sans
    for (i, c) in f.iter().enumerate() {
        if i > 0 && c.is_uppercase() && (f[i - 1].is_lowercase() || f[i - 1].is_numeric() || f[i - 1].is_uppercase() && f.get(i + 1).is_some_and(|n| n.is_lowercase())) { words.push(' '); }
        words.push(if *c == '_' { ' ' } else { *c });
    }
    let all: String = format!("{style}{words}").to_lowercase().replace(' ', "");
    const STYLE: [&str; 9] = ["bold", "italic", "oblique", "black", "heavy", "semibold", "regular", "medium", "light"];
    let kept = words.split(' ').filter(|w| !w.is_empty() && !STYLE.contains(&w.to_lowercase().as_str())).collect::<Vec<_>>().join(" ");
    let key: String = kept.to_lowercase().chars().filter(char::is_ascii_lowercase).collect();
    let family = match key.as_str() {
        "helvetica" | "arial" | "arialmt" | "" if key != "" || kept.is_empty() => "Arial".into(),
        "times" | "timesroman" | "timesnewroman" => "Times New Roman".into(),
        "courier" | "couriernew" => "Courier New".into(),
        "symbol" => "Symbol".into(),
        "zapfdingbats" => "Wingdings".into(),
        "arialnarrow" => "Arial Narrow".into(),
        _ => kept,
    };
    FontStyle { family, bold: weight >= 600 || has_any(&all, &["bold", "black", "heavy", "demi"]), italic: italic_angle != 0 || has_any(&all, &["oblique", "ital"]) }
}
fn category(family: &str) -> &'static str {
    let l = family.to_lowercase();
    if has_any(&l, &["courier", "mono", "consol", "code", "menlo", "typewriter"]) { return "Courier New"; }
    let serif = ["times", "serif", "georgia", "garamond", "roman", "cambria", "book", "merriweather", "playfair", "minion", "baskerville", "palatino", "caslon", "bodoni", "didot", "century", "constantia", "lora"];
    if has_any(&l, &serif) && !l.contains("sans") { "Times New Roman" } else { "Arial" }
}
/// A própria família, se estiver instalada neste Windows; senão, a mais próxima da mesma categoria.
fn resolve_font(family: &str) -> String {
    static CACHE: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let mut lock = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    lock.get_or_insert_with(HashMap::new).entry(family.into()).or_insert_with(|| {
        let missing = || -> windows::core::Result<bool> {
            unsafe {
                let (mut c, mut i, mut ok) = (None, 0, Default::default());
                crate::fonts::dwrite()?.GetSystemFontCollection(&mut c, false)?;
                if let Some(c) = c { c.FindFamilyName(&crate::text::hs(family), &mut i, &mut ok)?; return Ok(!ok.as_bool()); }
                Ok(false)
            }
        };
        if missing().unwrap_or(false) { category(family).into() } else { family.into() }
    }).clone()
}

// ---------- extração ----------
#[derive(Debug, Clone)]
struct TextObj { convertible: bool, mode: i32, scale: f32, style: FontStyle }
impl TextObj {
    fn of(a: &Api, obj: H) -> Self {
        let mut t = Self { convertible: !obj.is_null(), mode: 0, scale: 1.0, style: FontStyle::default() };
        if obj.is_null() { return t; }
        unsafe {
            t.mode = (a.render_mode)(obj);
            t.convertible = t.mode == 0; // 3 = invisível (camada de OCR); outros: contorno, máscara
            let font = (a.obj_font)(obj);
            let (mut name, mut angle, mut weight) = ([0u8; 512], 0, 0);
            if !font.is_null() { (a.font_name)(font, name.as_mut_ptr(), name.len()); (a.font_italic)(font, &mut angle); weight = (a.font_weight)(font).max(0); }
            t.style = parse_font(&String::from_utf8_lossy(name.split(|c| *c == 0).next().unwrap_or_default()), weight, angle);
            let mut m = Matrix::default();
            if (a.obj_matrix)(obj, &mut m) != 0 {
                let det = (m.a * m.d - m.b * m.c).abs();
                t.scale = if det > 0.0 { det.sqrt() } else { 1.0 };
                if m.b.abs() > 1e-3 || m.c.abs() > 1e-3 || m.a <= 0.0 || m.d <= 0.0 { t.convertible = false; } // girado ou espelhado
            }
        }
        t
    }
}
#[derive(Default)]
struct PageText { visible: Vec<Char>, invisible: Vec<Char>, objs: HashMap<H, TextObj> }

fn extract(p: &PdfPage, left: f32, top: f32) -> PageText {
    let a = p.a;
    let mut out = PageText::default();
    let mut pending: Vec<(H, Char)> = vec![];
    unsafe {
        let tp = (a.text_load)(p.h);
        if tp.is_null() { return out; }
        for i in 0..(a.count_chars)(tp) {
            let code = (a.unicode)(tp, i);
            let mut ch = Char { code: if code == 0 || code >= 0x110000 { 0xFFFD } else { code }, ..Default::default() };
            if (a.is_generated)(tp, i) != 0 { ch.generated = true; pending.push((std::ptr::null_mut(), ch)); continue; }
            let obj = (a.text_object)(tp, i);
            let t = out.objs.entry(obj).or_insert_with(|| TextObj::of(a, obj));
            let mut r = RectF::default();
            if (a.loose_box)(tp, i, &mut r) == 0 { t.convertible = false; continue; }
            let (mut ox, mut oy) = (0.0, 0.0);
            (a.char_origin)(tp, i, &mut ox, &mut oy);
            let angle = (a.char_angle)(tp, i);
            let (mut size, loose) = ((a.font_size)(tp, i) as f32 * t.scale, r.top - r.bottom);
            if loose > 0.0 && size > 0.0 && !(0.6..=2.2).contains(&(loose / size)) { size = loose / 1.15; } // escala escondida no Form XObject
            let (mut cr, mut cg, mut cb, mut ca) = (0, 0, 0, 255);
            if (a.fill_color)(tp, i, &mut cr, &mut cg, &mut cb, &mut ca) != 0 { ch.color = (cr & 255) << 16 | (cg & 255) << 8 | cb & 255; if ca < 255 { t.convertible = false; } }
            if angle > 1e-3 && angle < 6.282 || ch.code == 0xFFFD || code < 32 && code != 9 || size < 1.0 { t.convertible = false; }
            (ch.x0, ch.x1, ch.y0, ch.y1) = (r.left - left, r.right - left, top - r.top, top - r.bottom);
            (ch.baseline, ch.size, ch.font) = (top - oy as f32, size, t.style.clone());
            pending.push((obj, ch));
        }
        (a.text_close)(tp);
    }
    // decisão por objeto: inteiro em caixa de texto ou inteiro no fundo (nada aparece duas vezes)
    for (obj, ch) in pending {
        match out.objs.get(&obj).filter(|_| !ch.generated) {
            Some(t) if !t.convertible && t.mode == 3 => out.invisible.push(ch),
            Some(t) if !t.convertible => out.visible.push(Char { code: 32, generated: true, ..Default::default() }),
            _ => out.visible.push(ch),
        }
    }
    out
}

/// Tira da página (e dos Form XObjects) os objetos de texto que viraram caixas.
fn remove_text(p: &PdfPage, targets: &HashSet<H>) {
    fn walk(p: &PdfPage, form: H, depth: u32, targets: &HashSet<H>, found: &mut Vec<(H, H)>) {
        let a = p.a;
        unsafe {
            for i in 0..if form.is_null() { (a.count_objects)(p.h) } else { (a.form_count)(form) } {
                let o = if form.is_null() { (a.get_object)(p.h, i) } else { (a.form_object)(form, i as u32) };
                if o.is_null() { continue; }
                match (a.obj_type)(o) { 1 if targets.contains(&o) => found.push((form, o)), 5 if depth < 15 => walk(p, o, depth + 1, targets, found), _ => {} }
            }
        }
    }
    let mut found = vec![];
    walk(p, std::ptr::null_mut(), 0, targets, &mut found);
    for (form, o) in found { unsafe { if (if form.is_null() { (p.a.page_remove)(p.h, o) } else { (p.a.form_remove)(form, o) }) != 0 { (p.a.obj_destroy)(o); } } }
}

// ---------- páginas escaneadas ----------
struct Unit { text: String, x0: f32, y0: f32, x1: f32, y1: f32, size: f32 }
fn dist(p: &[u8], q: &[u8]) -> u8 { (0..3).map(|k| p[k].abs_diff(q[k])).max().unwrap_or(0) }
/// Mediana de cada canal.
fn median(px: &[[u8; 3]]) -> [u8; 3] { [0, 1, 2].map(|k| { let mut v: Vec<u8> = px.iter().map(|p| p[k]).collect(); let m = v.len() / 2; *v.select_nth_unstable(m).1 }) }

/// Apaga da imagem as linhas cujo entorno é liso (pinta com a cor do fundo) e as devolve como texto. Linhas sobre foto,
/// textura ou desenho ficam na imagem.
fn clear_units(d: &mut Dib, units: &[Unit], k: f32) -> Vec<Block> {
    let (w, h, stride) = (d.w as i32, d.ht as i32, d.stride());
    let px = d.pixels_mut();
    let mut blocks = vec![];
    let mut erased: Vec<[i32; 4]> = vec![];
    for u in units.iter().filter(|u| !u.text.trim().is_empty()) {
        const RING: i32 = 2;
        let pad = (((u.y1 - u.y0) * k * 0.12).ceil() as i32).max(2);
        let lo = |v: f32| ((v * k).floor() as i32).saturating_sub(pad);
        let hi = |v: f32| ((v * k).ceil() as i32).saturating_add(pad);
        let (l, t, r, b) = (lo(u.x0), lo(u.y0), hi(u.x1), hi(u.y1));
        if l < RING || t < RING || r > w - RING || b > h - RING || erased.iter().any(|e| l < e[2] && r > e[0] && t < e[3] && b > e[1]) { continue; }
        let at = |x: i32, y: i32| { let o = y as usize * stride + x as usize * 4; [px[o], px[o + 1], px[o + 2]] };
        let ring: Vec<_> = (t - RING..b + RING).flat_map(|y| (l - RING..r + RING).map(move |x| (x, y))).filter(|(x, y)| !((l..r).contains(x) && (t..b).contains(y))).map(|(x, y)| at(x, y)).collect();
        if ring.is_empty() { continue; }
        let bg = median(&ring);
        if ring.iter().filter(|p| dist(*p, &bg) <= 12).count() < ring.len() * 98 / 100 { continue; } // entorno não é liso
        let ink: Vec<_> = (t + pad..b - pad).flat_map(|y| (l + pad..r - pad).map(move |x| (x, y))).map(|(x, y)| at(x, y)).filter(|p| dist(p, &bg) >= 60).collect();
        if ink.len() < 3 { continue; }
        let c = median(&ink);
        for y in t..b { for p in px[y as usize * stride + l as usize * 4..][..(r - l) as usize * 4].chunks_exact_mut(4) { p[..3].copy_from_slice(&bg); } }
        erased.push([l, t, r, b]);
        let run = Run { text: u.text.encode_utf16().collect(), font: FontStyle::default(), size: u.size, color: (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32 };
        blocks.push(Block { lines: vec![Line { runs: vec![run], x0: u.x0, y0: u.y0, x1: u.x1, y1: u.y1, baseline: u.y1, size: u.size, last_x1: u.x1 }] });
    }
    blocks
}

// ---------- PPTX ----------
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;

fn xml(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o += "&amp;", '<' => o += "&lt;", '>' => o += "&gt;", '"' => o += "&quot;",
            '\u{FFFE}' | '\u{FFFF}' => {}
            c if c < ' ' && c != '\t' => o.push(' '),
            c => o.push(c),
        }
    }
    o
}
fn rel(id: &str, kind: &str, target: &str) -> String { format!(r#"<Relationship Id="{id}" Type="{REL}{kind}" Target="{target}"/>"#) }

/// Medidas em EMU. Um slide de cada vez: `begin`, `solid`/`picture`/`text`, `end`.
#[derive(Default)]
struct Deck { cx: i64, cy: i64, scale: f64, ox: f64, oy: f64, w: f32, h: f32, bg: String, shapes: String, rels: String, next: u32, slides: Vec<(String, String)>, media: Vec<(String, Vec<u8>)> }
impl Deck {
    fn size(&mut self, w: f32, h: f32) {
        let f = (51206400.0 / w.max(h) as f64).min(12700.0); // até 56 polegadas (limite do PowerPoint)
        (self.cx, self.cy) = (((w as f64 * f) as i64).max(914400), ((h as f64 * f) as i64).max(914400));
    }
    /// Página de w x h pontos, centralizada e sem distorcer se o tamanho for outro.
    fn begin(&mut self, w: f32, h: f32) {
        self.scale = (self.cx as f64 / w as f64).min(self.cy as f64 / h as f64);
        (self.ox, self.oy) = ((self.cx as f64 - w as f64 * self.scale) / 2.0, (self.cy as f64 - h as f64 * self.scale) / 2.0);
        (self.w, self.h, self.next) = (w, h, 2);
        for s in [&mut self.bg, &mut self.shapes, &mut self.rels] { s.clear(); }
    }
    fn letterboxed(&self) -> bool { self.ox.abs() > 1.0 || self.oy.abs() > 1.0 }
    fn id(&mut self) -> u32 { self.next += 1; self.next - 1 }
    fn emu(v: f64) -> i64 { v.round() as i64 }
    fn xfrm(&self, x: f32, y: f32, w: f32, h: f32) -> String {
        let s = |v: f32| v as f64 * self.scale;
        format!(r#"<a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>"#, Self::emu(self.ox + s(x)), Self::emu(self.oy + s(y)), Self::emu(s(w)).max(1), Self::emu(s(h)).max(1))
    }
    fn background(&mut self, d: &Dib) -> Res<()> {
        if !self.letterboxed() { if let Some(c) = uniform(d) {
            self.bg = format!(r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="{c:06X}"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#);
            return Ok(());
        } }
        let jpeg = photo_like(d);
        let data = ops::encoded(d, if jpeg { Format::Jpg } else { Format::Png }, 0.88, 0.0)?;
        let name = format!("image{}.{}", self.media.len() + 1, if jpeg { "jpeg" } else { "png" });
        self.media.push((format!("ppt/media/{name}"), data));
        self.rels += &rel("rId2", "image", &format!("../media/{name}"));
        let (id, x) = (self.id(), self.xfrm(0.0, 0.0, self.w, self.h));
        self.shapes += &format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Fundo {id}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{x}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#);
        Ok(())
    }
    /// Uma caixa por bloco; uma linha do PDF = um parágrafo (as quebras do original ficam).
    fn text(&mut self, b: &Block) {
        let (pitch, x0) = (b.pitch(), b.min(|l| l.x0));
        // com espaçamento exato, a primeira linha de base fica a uns 0,8 dele
        let top = if pitch > 0.0 { b.lines[0].baseline - 0.8 * pitch } else { b.min(|l| l.y0) };
        let width = (b.max(|l| l.x1) - x0) * 1.06 + b.max(|l| l.size).max(0.0) * 0.6; // folga: as métricas da fonte do Office diferem um pouco
        let (id, x) = (self.id(), self.xfrm(x0, top, width, b.max(|l| l.y1) - top));
        let mut s = format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Texto {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{x}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" rtlCol="0" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle/>"#);
        for l in &b.lines {
            s += "<a:p><a:pPr>";
            if pitch > 0.0 { s += &format!(r#"<a:lnSpc><a:spcPts val="{}"/></a:lnSpc>"#, Self::emu(pitch as f64 * self.scale / 12700.0 * 100.0).max(1)); }
            s += r#"<a:spcBef><a:spcPts val="0"/></a:spcBef><a:spcAft><a:spcPts val="0"/></a:spcAft></a:pPr>"#;
            for r in &l.runs {
                let size = (Self::emu(r.size as f64 * self.scale / 12700.0 * 2.0) * 50).max(100); // meio ponto
                let face = xml(&resolve_font(&r.font.family));
                s += &format!(r#"<a:r><a:rPr lang="pt-BR" sz="{size}" b="{}" i="{}" dirty="0"><a:solidFill><a:srgbClr val="{:06X}"/></a:solidFill><a:latin typeface="{face}"/><a:cs typeface="{face}"/></a:rPr><a:t>{}</a:t></a:r>"#,
                    r.font.bold as u8, r.font.italic as u8, r.color, xml(&String::from_utf16_lossy(&r.text)));
            }
            s += "</a:p>";
        }
        self.shapes += &s;
        self.shapes += "</p:txBody></p:sp>";
    }
    fn end(&mut self) {
        self.slides.push((format!(r#"{HEAD}<p:sld {NS}><p:cSld>{}<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#, self.bg, self.shapes),
            format!("{HEAD}{RELS}{}{}</Relationships>", rel("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"), self.rels)));
    }
    fn save(self, path: &Path) -> Option<()> {
        // Partes fixas (tema, mestre e layout em branco do modelo do python-pptx, MIT), embutidas no Vizu.
        let part = |id| resource(id).filter(|r| !r.is_empty());
        let (master, layout, theme, text_style) = (part(320)?, part(321)?, part(322)?, String::from_utf8_lossy(part(323)?));
        if self.slides.is_empty() { return None; }
        let (mut types, mut ids, mut pres) = (String::new(), String::new(), String::new());
        const MAIN: &str = "application/vnd.openxmlformats-officedocument.presentationml.";
        let kind = |p: &str, t: &str| format!(r#"<Override PartName="/{p}" ContentType="{t}+xml"/>"#);
        for (p, t) in [("ppt/presentation.xml", "presentation.main"), ("ppt/slideMasters/slideMaster1.xml", "slideMaster"), ("ppt/slideLayouts/slideLayout1.xml", "slideLayout")] { types += &kind(p, &format!("{MAIN}{t}")); }
        types += &kind("ppt/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme");
        for t in ["presProps", "viewProps", "tableStyles"] { types += &kind(&format!("ppt/{t}.xml"), &format!("{MAIN}{t}")); }
        types += &kind("docProps/core.xml", "application/vnd.openxmlformats-package.core-properties");
        types += &kind("docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties");
        for i in 0..self.slides.len() {
            let n = i + 1;
            types += &kind(&format!("ppt/slides/slide{n}.xml"), &format!("{MAIN}slide"));
            ids += &format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, 10 + i);
            pres += &rel(&format!("rId{}", 10 + i), "slide", &format!("slides/slide{n}.xml"));
        }
        let x = |s: String| format!("{HEAD}{s}").into_bytes();
        let rels = |l: &[String]| x(format!("{RELS}{}</Relationships>", l.concat()));
        let mut files: Vec<(String, Vec<u8>)> = [
            ("[Content_Types].xml", x(format!(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/>{types}</Types>"#))),
            ("_rels/.rels", rels(&[rel("rId1", "officeDocument", "ppt/presentation.xml"), r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>"#.into(), rel("rId3", "extended-properties", "docProps/app.xml")])),
            ("docProps/core.xml", x(r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator>Vizu</dc:creator></cp:coreProperties>"#.into())),
            ("docProps/app.xml", x(format!(r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Vizu</Application><Slides>{}</Slides></Properties>"#, self.slides.len()))),
            ("ppt/presentation.xml", x(format!(r#"<p:presentation {NS} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{}" cy="{}"/><p:notesSz cx="6858000" cy="9144000"/>{text_style}</p:presentation>"#, self.cx, self.cy))),
            ("ppt/_rels/presentation.xml.rels", rels(&[rel("rId1", "slideMaster", "slideMasters/slideMaster1.xml"), rel("rId2", "theme", "theme/theme1.xml"), rel("rId3", "presProps", "presProps.xml"), rel("rId4", "viewProps", "viewProps.xml"), rel("rId5", "tableStyles", "tableStyles.xml"), pres])),
            ("ppt/presProps.xml", x(format!("<p:presentationPr {NS}/>"))),
            ("ppt/viewProps.xml", x(format!(r#"<p:viewPr {NS}><p:normalViewPr><p:restoredLeft sz="15620"/><p:restoredTop sz="94660"/></p:normalViewPr><p:gridSpacing cx="76200" cy="76200"/></p:viewPr>"#))),
            ("ppt/tableStyles.xml", x(r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"/>"#.into())),
            ("ppt/slideMasters/slideMaster1.xml", master.to_vec()),
            ("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels(&[rel("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"), rel("rId2", "theme", "../theme/theme1.xml")])),
            ("ppt/slideLayouts/slideLayout1.xml", layout.to_vec()),
            ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", rels(&[rel("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")])),
            ("ppt/theme/theme1.xml", theme.to_vec()),
        ].map(|(n, d)| (n.to_string(), d)).into();
        for (i, (s, r)) in self.slides.into_iter().enumerate() { files.push((format!("ppt/slides/slide{}.xml", i + 1), s.into())); files.push((format!("ppt/slides/_rels/slide{}.xml.rels", i + 1), r.into())); }
        files.extend(self.media);
        // grava num temporário e renomeia no fim
        let z = zip(&files)?;
        let tmp = PathBuf::from(format!("{}.tmp", path.display()));
        let _ = fs::remove_file(&tmp);
        ops::write_new(&tmp, &z).and_then(|_| Ok(fs::rename(&tmp, path)?)).inspect_err(|_| { let _ = fs::remove_file(&tmp); }).ok()
    }
}
/// ZIP sem compressão (as imagens já são comprimidas). None se passar de 4 GB (sem ZIP64).
fn zip(files: &[(String, Vec<u8>)]) -> Option<Vec<u8>> {
    let table: Vec<u32> = (0..256).map(|i| (0..8).fold(i, |c, _| if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 })).collect();
    let (mut z, mut dir) = (vec![], vec![]);
    for (name, data) in files {
        if z.len() + data.len() > 0xFFFF0000 { return None; }
        let crc = !data.iter().fold(!0u32, |c, b| table[((c ^ *b as u32) & 255) as usize] ^ (c >> 8));
        let off = z.len() as u32;
        let mut common = vec![20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0]; // versão, nomes em UTF-8, sem compressão, 1980-01-01
        for v in [crc, data.len() as u32, data.len() as u32] { common.extend(v.to_le_bytes()); }
        common.extend((name.len() as u16).to_le_bytes()); common.extend([0, 0]);
        z.extend(b"PK\x03\x04"); z.extend(&common); z.extend(name.bytes()); z.extend(data);
        dir.extend(b"PK\x01\x02\x14\0"); dir.extend(&common); dir.extend([0; 10]); dir.extend(off.to_le_bytes()); dir.extend(name.bytes());
    }
    let (at, n) = (u32::try_from(z.len()).ok()?, u16::try_from(files.len()).ok()?);
    z.extend(&dir);
    z.extend(b"PK\x05\x06\0\0\0\0");
    for v in [n, n] { z.extend(v.to_le_bytes()); }
    for v in [dir.len() as u32, at] { z.extend(v.to_le_bytes()); }
    z.extend([0, 0]);
    Some(z)
}

/// Fundo de uma cor só? Então vira a cor do slide e nenhuma imagem é gravada.
fn uniform(d: &Dib) -> Option<u32> {
    let px = d.pixels();
    let f = &px[..4];
    px.chunks_exact(4).all(|p| dist(p, f) <= 2).then(|| (f[2] as u32) << 16 | (f[1] as u32) << 8 | f[0] as u32)
}
/// Foto ou degradê (muitas cores)? JPEG fica bem menor sem perda visível; desenhos e texto ficam em PNG.
fn photo_like(d: &Dib) -> bool {
    let (px, w, h) = (d.pixels(), d.w as usize, d.ht as usize);
    let mut seen = HashSet::new();
    (0..160 * 160).any(|i| { let p = &px[(i / 160 * h / 160 * w + i % 160 * w / 160) * 4..]; seen.insert([p[0], p[1], p[2]]); seen.len() > 1024 })
}

// ---------- conversão ----------
/// 150 DPI, limitada a 40 milhões de pixels.
fn pixel_scale(w: f32, h: f32) -> f32 {
    let s = 150.0 / 72.0;
    if w * s * h * s > 40e6 { (40e6 / (w * h)).sqrt() } else { s }
}
fn page_image(p: &PdfPage, w: f32, h: f32) -> Option<Dib> {
    let s = pixel_scale(w, h);
    let side = |v: f32| ((v * s).round() as u32).max(1);
    p.render(side(w), side(h), false)
}
/// Uma página no modo editável. None: ela deve virar imagem.
fn editable_page(p: &PdfPage, deck: &mut Deck, w: f32, h: f32, st: &mut Stats) -> Option<()> {
    let mut b = RectF::default();
    if unsafe { (p.a.rotation)(p.h) != 0 || (p.a.page_box)(p.h, &mut b) == 0 } { return None; }
    let text = extract(p, b.left, b.top);
    let mut blocks = group_blocks(group_lines(&text.visible));
    st.kept_objects += text.objs.values().filter(|o| !o.convertible && o.mode != 3).count() as u32;
    let scan = blocks.is_empty();
    if !scan { remove_text(p, &text.objs.iter().filter(|(h, o)| o.convertible && !h.is_null()).map(|(h, _)| *h).collect()); }
    let mut d = page_image(p, w, h)?;
    if scan { // sem texto visível: página escaneada (camada invisível ou OCR do Windows) ou só desenho
        let s = pixel_scale(w, h);
        let units: Vec<Unit> = if !text.invisible.is_empty() {
            group_lines(&text.invisible).iter().map(|l| Unit { text: l.text(), x0: l.x0, y0: l.y0, x1: l.x1, y1: l.y1, size: l.size }).collect()
        } else {
            ocr::recognize(d.pixels(), d.w, d.ht, d.stride(), true).map(|r| r.lines).unwrap_or_default().into_iter()
                .map(|b| Unit { text: b.text, x0: b.x0 / s, y0: b.y0 / s, x1: b.x1 / s, y1: b.y1 / s, size: ((b.y1 - b.y0) / s / 0.95).max(4.0) }).collect()
        };
        blocks = clear_units(&mut d, &units, s);
    }
    deck.begin(w, h);
    deck.background(&d).ok()?;
    blocks.iter().for_each(|b| deck.text(b));
    deck.end();
    st.blocks += blocks.len() as u32;
    if blocks.is_empty() { st.images += 1; } else { st.editable += 1; }
    Some(())
}

/// Sem o PDFium: páginas como imagem pelo leitor do Windows (nada editável, mas o arquivo sai).
fn images_only(src: &Path, out: &Path, st: &mut Stats) -> Option<()> {
    let i = convert::file_info(src).unwrap_or_default();
    let pt = |mm: f64, d: f32| if mm > 0.0 { (mm / 25.4 * 72.0) as f32 } else { d };
    let (w, h) = (pt(i.page_wmm, 720.0), pt(i.page_hmm, 405.0));
    let cx = (w.max(h) * 150.0 / 72.0).round() as u32;
    let mut next = Some(convert::render_file(src, cx, 0).ok()?);
    let pages = next.as_ref()?.pages;
    let mut deck = Deck::default();
    deck.size(w, h);
    for p in 0..pages {
        let Some(r) = next.take().or_else(|| convert::render_file(src, cx, p).ok()) else { continue };
        let Ok(d) = ops::apply(&r.dib, &Edit::default(), true) else { continue }; // sem transparência
        let k = w.max(h) / d.w.max(d.ht) as f32; // proporção da imagem da página
        deck.begin(d.w as f32 * k, d.ht as f32 * k);
        let _ = deck.background(&d);
        deck.end();
        st.pages += 1;
        st.images += 1;
    }
    deck.save(out)
}

/// `dll` None = o motor embutido.
pub fn convert(src: &Path, out: &Path, dll: Option<&Path>) -> Res<Stats> {
    let mut st = Stats::default();
    let a = match Engine::get(dll) {
        Ok(a) => a,
        Err(e) => {
            st.note = e.into();
            return images_only(src, out, &mut st).map(|_| st).ok_or_else(|| Error::msg(format!("não foi possível converter ({e})")));
        }
    };
    st.engine = true;
    let data = fs::metadata(src).ok().filter(|m| m.len() <= 512 << 20).and_then(|_| fs::read(src).ok()).ok_or_else(|| Error::msg("não foi possível ler o PDF"))?;
    let doc = Doc::open(&a, &data).map_err(Error::msg)?;
    let mut deck = Deck::default();
    for i in 0..doc.pages() {
        let Some(p) = doc.page(i) else { continue };
        let (w, h) = p.size();
        if !(w >= 1.0 && h >= 1.0) { continue; }
        if deck.cx == 0 { deck.size(w, h); }
        st.pages += 1;
        let done = editable_page(&p, &mut deck, w, h, &mut st).is_some();
        drop(p);
        if !done { // a página intacta (recarregada) vira imagem
            if let Some(d) = doc.page(i).and_then(|p| page_image(&p, w, h)) { deck.begin(w, h); let _ = deck.background(&d); deck.end(); st.images += 1; }
        }
    }
    if deck.slides.is_empty() { return Err(Error::msg("nenhuma página convertida")); }
    deck.save(out).ok_or_else(|| Error::msg("não foi possível gravar o PPTX"))?;
    Ok(st)
}

/// Porte do tests/pptx_tests.cpp.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formats::find, text::{temp_dir, unique_path}, win::Com};
    #[test]
    fn fontes() {
        let f = |n: &str| { let f = parse_font(n, 0, 0); (f.family, f.bold, f.italic) };
        assert_eq!(f("ABCDEF+TimesNewRomanPS-BoldItalicMT"), ("Times New Roman".into(), true, true));
        assert_eq!(f("Helvetica-Bold"), ("Arial".into(), true, false));
        assert_eq!(f("XYZABC+OpenSans-SemiboldItalic"), ("Open Sans".into(), true, true));
        assert_eq!([f("ABCSans_Pro").0, f("").0, f("Bold").0, f("微软雅黑").0], ["ABC Sans Pro", "Arial", "Arial", "微软雅黑"]);
        assert!(parse_font("X", 700, -12) == FontStyle { family: "X".into(), bold: true, italic: true });
        assert_eq!([category("Garamond Premier"), category("Fira Mono"), category("PT Sans Book")], ["Times New Roman", "Courier New", "Arial"]);
    }
    #[test]
    fn agrupa() {
        let mut chars = vec![];
        let mut word = |w: &str, mut x: f32, base: f32| {
            for c in w.chars() { chars.push(Char { code: c as u32, x0: x, x1: x + 5.0, y0: base - 8.0, y1: base + 2.0, baseline: base, size: 10.0, ..Default::default() }); x += 5.0; }
            x
        };
        let e = word("Olá", 10.0, 20.0);
        word("mundo", e + 3.0, 20.0); word("longe", 300.0, 20.0); word("linha2", 10.0, 32.0);
        let l = group_lines(&chars);
        assert_eq!(l.iter().map(Line::text).collect::<Vec<_>>(), ["Olá mundo", "longe", "linha2"]);
        let b = group_blocks(l);
        assert_eq!(b.iter().map(|b| b.lines.len()).collect::<Vec<_>>(), [2, 1]); // junta por cima da linha intercalada
        let half = |code, x0| Char { code, x0, x1: x0, size: 10.0, ..Default::default() };
        assert_eq!(group_lines(&[half(0xD83D, 0.0), half(0xDE00, 1.0)])[0].text(), "😀"); // o PDFium entrega as metades separadas
    }

    /// PDF mínimo: o PDFium refaz a tabela xref.
    fn pdf(content: &str, extra: &[u8], res: &str) -> Vec<u8> {
        let mut b = format!("%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj\n\
            3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 720 405] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> {res} >> >> endobj\n\
            4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> endobj\n\
            6 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Times-BoldItalic /Encoding /WinAnsiEncoding >> endobj\n", content.len()).into_bytes();
        b.extend(extra);
        b.extend(b"trailer << /Root 1 0 R >>\n%%EOF\n");
        b
    }
    fn go(b: &[u8]) -> Res<(Stats, Vec<u8>)> {
        let (src, out) = (unique_path(&temp_dir(), format!("vizu-pptx-{:?}", std::thread::current().id()), ".pdf"), unique_path(&temp_dir(), format!("vizu-pptx-{:?}", std::thread::current().id()), ".pptx"));
        fs::write(&src, b).unwrap();
        let r = convert(&src, &out, None);
        fs::remove_file(&src).unwrap();
        let z = fs::read(&out);
        let _ = fs::remove_file(&out);
        assert!(!PathBuf::from(format!("{}.tmp", out.display())).exists() && z.is_ok() == r.is_ok());
        Ok((r?, z.unwrap()))
    }
    /// Uma parte do ZIP (sem compressão).
    fn part(z: &[u8], name: &str) -> String {
        let mut p = 0;
        while z[p..].starts_with(b"PK\x03\x04") {
            let n = |o: usize, s: usize| z[p + o..][..s].iter().rev().fold(0usize, |v, b| v << 8 | *b as usize);
            let (size, len) = (n(18, 4), n(26, 2));
            let at = p + 30 + len;
            if &z[p + 30..at] == name.as_bytes() { return String::from_utf8_lossy(&z[at..at + size]).into_owned(); }
            p = at + size;
        }
        String::new()
    }
    fn slide(b: &[u8]) -> (Stats, String, Vec<u8>) { let (s, z) = go(b).unwrap(); (s, part(&z, "ppt/slides/slide1.xml"), z) }
    #[track_caller]
    fn has(s: &str, l: &[&str]) { for k in l { assert!(s.contains(k), "falta {k} em {s}"); } }

    #[test]
    fn texto_editavel_e_fundo() {
        let _c = Com::sta();
        let (st, s, z) = slide(&pdf("q 0.1 0.4 0.7 rg 40 40 200 100 re f Q BT /F1 28 Tf 50 300 Td (T\\355tulo do slide) Tj ET BT /F1 16 Tf 50 260 Td (Primeira linha) Tj 0 -20 Td (Segunda linha) Tj ET BT /F2 14 Tf 400 300 Td (Estilo) Tj ET", b"", ""));
        assert_eq!((st.engine, st.pages, st.editable, st.blocks), (true, 1, 1, 3));
        has(&s, &["<a:t>Título do slide</a:t>", "<a:t>Primeira linha</a:t></a:r></a:p><a:p>", "<a:t>Segunda linha</a:t>", "typeface=\"Times New Roman\"", "b=\"1\" i=\"1\"", "<p:pic>", "sz=\"2800\""]);
        assert!(find(&z, b"ppt/media/image1.png").is_some());
        has(&part(&z, "ppt/presentation.xml"), &["cx=\"9144000\" cy=\"5143500\""]);
        assert!(!part(&z, "ppt/theme/theme1.xml").is_empty() && !part(&z, "ppt/slideMasters/slideMaster1.xml").is_empty());
        // fundo liso: cor do slide, sem imagem
        let (_, s, _) = slide(&pdf("q 0.12 0.2 0.28 rg 0 0 720 405 re f Q BT 1 1 1 rg /F1 30 Tf 50 200 Td (Branco) Tj ET", b"", ""));
        has(&s, &["<p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"1F3347\"/>", "<a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:latin typeface=\"Arial\"/>"]);
        assert!(!s.contains("<p:pic>"));
    }
    #[test]
    fn girado_form_e_escala() {
        let _c = Com::sta();
        let (st, s, _) = slide(&pdf("BT /F1 20 Tf 50 300 Td (Reto) Tj ET BT /F1 20 Tf 0 1 -1 0 600 100 Tm (Girado) Tj ET", b"", ""));
        has(&s, &[">Reto<", "<p:pic>"]);
        assert!(!s.contains("Girado") && st.kept_objects == 1);
        // texto dentro de Form XObject sai do fundo, que fica liso
        let f = "BT /F1 24 Tf 60 250 Td (Dentro do form) Tj ET";
        let form = format!("7 0 obj << /Type /XObject /Subtype /Form /BBox [0 0 720 405] /Resources << /Font << /F1 5 0 R >> >> /Length {} >> stream\n{f}\nendstream endobj\n", f.len());
        let (_, s, _) = slide(&pdf("/Fx1 Do", form.as_bytes(), "/XObject << /Fx1 7 0 R >>"));
        has(&s, &[">Dentro do form<", "<p:bg>"]);
        assert!(!s.contains("<p:pic>"));
        has(&slide(&pdf("BT /F1 1 Tf 20 0 0 20 50 200 Tm (Escala) Tj ET", b"", "")).1, &["sz=\"2000\""]);
    }
    #[test]
    fn escaneado() {
        let _c = Com::sta();
        let img: Vec<u8> = (0..405).flat_map(|y| (0..720).flat_map(move |x| [if (52..200).contains(&x) && (95..112).contains(&y) { 0 } else { 255 }; 3])).collect();
        let mut o = format!("7 0 obj << /Type /XObject /Subtype /Image /Width 720 /Height 405 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >> stream\n", img.len()).into_bytes();
        o.extend(img); o.extend(b"\nendstream endobj\n");
        let (_, s, _) = slide(&pdf("q 720 0 0 405 0 0 cm /Im1 Do Q BT 3 Tr /F1 20 Tf 50 295 Td (Linha reconhecida) Tj ET", &o, "/XObject << /Im1 7 0 R >>"));
        has(&s, &[">Linha reconhecida<", "<p:bg>", "<a:srgbClr val=\"000000\"/></a:solidFill><a:latin"]);
    }
    /// Uso manual, para comparar com o pptx-tests.exe do C++: VIZU_PDF e VIZU_PPTX.
    #[test]
    fn compara() {
        let _c = Com::sta();
        if let (Some(a), Some(b)) = (std::env::var_os("VIZU_PDF"), std::env::var_os("VIZU_PPTX")) { println!("{:?}", convert(Path::new(&a), Path::new(&b), None).unwrap()); }
    }
    #[test]
    fn invalidos() {
        let _c = Com::sta();
        assert_eq!(go(b"nada").unwrap_err().to_string(), "PDF inválido ou danificado");
        assert_eq!(convert(Path::new("C:\\nao-existe.pdf"), Path::new("C:\\nao-sai.pptx"), None).unwrap_err().to_string(), "não foi possível ler o PDF");
        let b = pdf("BT /F1 28 Tf 50 300 Td (Texto) Tj ET", b"", "");
        for n in (0..b.len()).step_by(29) { let _ = go(&b[..n]); }
    }
}

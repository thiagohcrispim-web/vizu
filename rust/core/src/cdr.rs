//! CorelDRAW (CDR/CMX) lido de verdade pela libcdr, sem o Inkscape: PDF vetorial, SVG e imagem em alta resolução.
//! A libcdr entrega a página ao `vector_sink` pela ponte em C++ de core/native/cdr_shim.cc.
use crate::{dib::Dib, error::{Error, Res}, ops, pdfium::{Doc, Engine}, text::ext_of, vector_sink::{self, Fail}};
use std::{collections::HashMap, ffi::{c_int, c_ulong}, fmt::Write, fs, path::Path};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pt { pub x: f64, pub y: f64 }
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg { Move(Pt), Line(Pt), Curve(Pt, Pt, Pt), Close }
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop { pub offset: f64, pub rgb: u32, pub opacity: f64 }
/// Coordenadas dos degradês em unidades da caixa do objeto, y para baixo.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Paint {
    #[default] None,
    Solid { rgb: u32, opacity: f64 },
    Linear { stops: Vec<Stop>, from: Pt, to: Pt },
    Radial { stops: Vec<Stop>, center: Pt, r: f64 },
}
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke { pub width: f64, pub rgb: u32, pub opacity: f64, pub dash: Vec<f64>, pub cap: u8, pub join: u8 }
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Path { segs: Vec<Seg>, even_odd: bool, fill: Paint, stroke: Option<Stroke> },
    /// RGBA direto; cantos da imagem na página.
    Image { w: u32, h: u32, rgba: Vec<u8>, tl: Pt, tr: Pt, bl: Pt },
}
/// Tamanho e coordenadas em pontos, origem em cima à esquerda.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page { pub w: f64, pub h: f64, pub items: Vec<Item> }
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing { pub pages: Vec<Page> }

pub fn is_cdr(p: &Path) -> bool { matches!(ext_of(p).as_str(), ".cdr" | ".cmx") }

/// Ok sempre traz pelo menos uma página.
pub fn read(p: &Path) -> Res<Drawing> {
    let data = fs::metadata(p).ok().filter(|m| (16..=256 << 20).contains(&m.len())).and_then(|_| fs::read(p).ok()).ok_or_else(|| Error::msg("não foi possível ler o arquivo"))?;
    vector_sink::parse(&data).map_err(|e| Error::msg(match e {
        Fail::NotCorel => "versão do CorelDRAW não suportada",
        Fail::Broken => "o desenho não pôde ser lido (arquivo danificado ou versão não suportada)",
    }))
}

/// Até 3 casas, sem zeros à direita.
fn num(v: f64) -> String {
    let s = format!("{:.3}", if v.is_finite() { v } else { 0.0 });
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0" } else { s }.into()
}
fn nums(l: &[f64]) -> String { l.iter().map(|v| num(*v)).collect::<Vec<_>>().join(" ") }

// ---------- PDF ----------
extern "C" { // zlib, dentro da libvizucdr.a
    fn compressBound(n: c_ulong) -> c_ulong;
    fn compress2(out: *mut u8, out_len: *mut c_ulong, data: *const u8, n: c_ulong, level: c_int) -> c_int;
}
fn deflate(b: &[u8]) -> Res<Vec<u8>> {
    let fail = || Error::msg("não foi possível gravar o PDF");
    unsafe {
        let len = c_ulong::try_from(b.len()).ok().filter(|n| *n < 1 << 31).ok_or_else(fail)?;
        let mut n = compressBound(len);
        let mut out = vec![0; n as usize];
        if compress2(out.as_mut_ptr(), &mut n, b.as_ptr(), len, 6) != 0 { return Err(fail()); }
        out.truncate(n as usize);
        Ok(out)
    }
}
fn rgb(c: u32) -> String { nums(&[c >> 16, c >> 8, c].map(|v| (v & 255) as f64 / 255.0)) }

#[derive(Default)]
struct PdfOut { objs: Vec<Vec<u8>> }
impl PdfOut {
    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize { self.objs.push(body.into()); self.objs.len() }
    fn stream(&mut self, dict: &str, data: &[u8]) -> Res<usize> {
        let z = deflate(data)?;
        let mut o = format!("<< {dict} /Filter /FlateDecode /Length {} >>\nstream\n", z.len()).into_bytes();
        o.extend(z);
        o.extend(b"\nendstream");
        Ok(self.add(o))
    }
    fn page(&mut self, pg: &Page, parent: usize) -> Res<usize> {
        let (mut c, mut gs, mut sh, mut xo) = (String::new(), String::new(), String::new(), String::new());
        let mut alphas: HashMap<String, usize> = HashMap::new();
        let mut alpha = |o: &mut Self, fill: f64, stroke: f64| {
            if fill >= 1.0 && stroke >= 1.0 { return String::new(); }
            let (n, k) = (alphas.len() + 1, format!("/ca {} /CA {}", num(fill), num(stroke)));
            let n = *alphas.entry(k).or_insert_with_key(|k| { let id = o.add(format!("<< /Type /ExtGState {k} >>")); gs += &format!("/GS{n} {id} 0 R "); n });
            format!("/GS{n} gs ")
        };
        let at = |p: &Pt| [p.x, pg.h - p.y];
        let (mut shades, mut images) = (0, 0);
        for it in &pg.items {
            match it {
                Item::Image { w, h, rgba, tl, tr, bl } => {
                    if *w == 0 || *h == 0 { continue; }
                    let dims = format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /BitsPerComponent 8");
                    let mut mask = String::new();
                    if rgba.chunks_exact(4).any(|p| p[3] != 255) {
                        let id = self.stream(&format!("{dims} /ColorSpace /DeviceGray"), &rgba.chunks_exact(4).map(|p| p[3]).collect::<Vec<_>>())?;
                        mask = format!(" /SMask {id} 0 R");
                    }
                    let id = self.stream(&format!("{dims} /ColorSpace /DeviceRGB{mask}"), &rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>())?;
                    images += 1;
                    xo += &format!("/Im{images} {id} 0 R ");
                    // espaço da imagem: (0,0) = canto de baixo à esquerda, (0,1) = canto de cima
                    c += &format!("q {} cm /Im{images} Do Q\n", nums(&[tr.x - tl.x, tl.y - tr.y, tl.x - bl.x, bl.y - tl.y, bl.x, pg.h - bl.y]));
                }
                Item::Path { segs, even_odd, fill, stroke } => {
                    let path: String = segs.iter().map(|s| match s {
                        Seg::Move(p) => nums(&at(p)) + " m ",
                        Seg::Line(p) => nums(&at(p)) + " l ",
                        Seg::Curve(a, b, p) => nums(&[at(a), at(b), at(p)].concat()) + " c ",
                        Seg::Close => "h ".into(),
                    }).collect();
                    if path.is_empty() { continue; }
                    let mut solid = |o: &mut Self, color: u32, op: f64| format!("q {}{} rg {path}{} Q\n", alpha(o, op, 1.0), rgb(color), if *even_odd { "f*" } else { "f" });
                    match fill {
                        Paint::None => {}
                        Paint::Solid { rgb, opacity } => c += &solid(self, *rgb, *opacity),
                        Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => if let Some(first) = stops.first() {
                            let op = stops.iter().map(|s| s.opacity).sum::<f64>() / stops.len() as f64;
                            let [x0, y0, x1, y1] = bounds(segs);
                            if x1 - x0 < 1e-3 || y1 - y0 < 1e-3 { c += &solid(self, first.rgb, op); } else {
                                let coords = match fill {
                                    Paint::Radial { center, r, .. } => format!("/ShadingType 3 /Coords [{}]", nums(&[center.x, center.y, 0.0, center.x, center.y, *r])),
                                    Paint::Linear { from, to, .. } => format!("/ShadingType 2 /Coords [{}]", nums(&[from.x, from.y, to.x, to.y])),
                                    _ => String::new(),
                                };
                                let id = self.add(format!("<< {coords} /ColorSpace /DeviceRGB /Function {} /Extend [true true] >>", function(stops, first)));
                                shades += 1;
                                sh += &format!("/Sh{shades} {id} 0 R ");
                                // recorta pelo caminho; a caixa do objeto vira o quadrado unitário (y para baixo, como no SVG)
                                c += &format!("q {}{path}{} n {} 0 0 {} {} cm /Sh{shades} sh Q\n", alpha(self, op, 1.0), if *even_odd { "W*" } else { "W" }, num(x1 - x0), num(y0 - y1), nums(&[x0, pg.h - y0]));
                            }
                        },
                    }
                    if let Some(s) = stroke {
                        let dash: String = s.dash.iter().map(|d| num(*d) + " ").collect();
                        c += &format!("q {}{} w {} J {} j [{dash}] 0 d {} RG {path}S Q\n", alpha(self, 1.0, s.opacity), num(s.width), s.cap, s.join, rgb(s.rgb));
                    }
                }
            }
        }
        let content = self.stream("", c.as_bytes())?;
        let mut res = String::from("<< /ProcSet [/PDF /ImageC /ImageB]");
        for (k, v) in [("ExtGState", gs), ("Shading", sh), ("XObject", xo)] { if !v.is_empty() { res += &format!(" /{k} << {v}>>"); } }
        Ok(self.add(format!("<< /Type /Page /Parent {parent} 0 R /MediaBox [0 0 {}] /Resources {res} >> /Contents {content} 0 R >>", nums(&[pg.w, pg.h]))))
    }
}
/// Caixa dos pontos: x0, y0, x1, y1.
fn bounds(segs: &[Seg]) -> [f64; 4] {
    let mut b = [1e30, 1e30, -1e30, -1e30];
    let mut p = |p: &Pt| b = [f64::min(b[0], p.x), f64::min(b[1], p.y), f64::max(b[2], p.x), f64::max(b[3], p.y)];
    for s in segs { match s { Seg::Move(a) | Seg::Line(a) => p(a), Seg::Curve(a, b, c) => { p(a); p(b); p(c); } Seg::Close => {} } }
    b
}
/// Função de cor do degradê, de 0 a 1.
fn function(stops: &[Stop], first: &Stop) -> String {
    let two = |a: &Stop, b: &Stop| format!("<< /FunctionType 2 /Domain [0 1] /C0 [{}] /C1 [{}] /N 1 >>", rgb(a.rgb), rgb(b.rgb));
    let mut s = stops.to_vec();
    if first.offset > 0.0 { s.insert(0, Stop { offset: 0.0, ..*first }); }
    let last = s[s.len() - 1];
    if last.offset < 1.0 { s.push(Stop { offset: 1.0, ..last }); }
    if s.len() < 3 { return two(&s[0], &s[s.len() - 1]); }
    let fns: String = s.windows(2).map(|p| two(&p[0], &p[1]) + " ").collect();
    let bounds: String = s[1..s.len() - 1].iter().enumerate().map(|(i, s)| num((s.offset + i as f64 * 1e-6).clamp(1e-4, 1.0 - 1e-4)) + " ").collect();
    format!("<< /FunctionType 3 /Domain [0 1] /Functions [{fns}] /Bounds [{bounds}] /Encode [{}] >>", "0 1 ".repeat(s.len() - 1))
}

pub fn pdf(d: &Drawing) -> Res<Vec<u8>> {
    let mut o = PdfOut::default();
    let (catalog, pages) = (o.add(""), o.add(""));
    let mut kids = String::new();
    for p in &d.pages { kids += &format!("{} 0 R ", o.page(p, pages)?); }
    o.objs[pages - 1] = format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", d.pages.len()).into();
    o.objs[catalog - 1] = format!("<< /Type /Catalog /Pages {pages} 0 R >>").into();
    let info = o.add("<< /Producer (Vizu) /Creator (Vizu - CorelDRAW para PDF) >>");
    let mut out = b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let size = o.objs.len() + 1;
    let mut xref = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for (i, b) in o.objs.iter().enumerate() {
        xref += &format!("{:010} 00000 n \n", out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes()); out.extend(b); out.extend(b"\nendobj\n");
    }
    let at = out.len();
    out.extend(format!("{xref}trailer\n<< /Size {size} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{at}\n%%EOF\n").bytes());
    Ok(out)
}

// ---------- SVG ----------
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { o.push(if i <= c.len() { T[(v >> (18 - 6 * i)) as usize & 63] as char } else { '=' }); }
    }
    o
}
fn png(w: u32, h: u32, rgba: &[u8]) -> Res<Vec<u8>> {
    let mut d = Dib::new(w, h).ok_or_else(|| Error::msg("memória insuficiente"))?;
    for (o, p) in d.pixels_mut().chunks_exact_mut(4).zip(rgba.chunks_exact(4)) { let m = |c: u8| (c as u32 * p[3] as u32 / 255) as u8; o.copy_from_slice(&[m(p[2]), m(p[1]), m(p[0]), p[3]]); }
    ops::encoded(&d, ops::Format::Png, 1.0, 0.0)
}

pub fn svg(pg: &Page) -> Res<String> {
    let (w, h) = (num(pg.w), num(pg.h));
    let mut s = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"1.1\" width=\"{w}pt\" height=\"{h}pt\" viewBox=\"0 0 {w} {h}\">\n");
    let p = |p: &Pt| nums(&[p.x, p.y]);
    let mut grads = 0;
    for it in &pg.items {
        match it {
            Item::Image { w, h, rgba, tl, tr, bl } => {
                let Ok(png) = png(*w, *h, rgba) else { continue };
                s += &format!("<image x=\"0\" y=\"0\" width=\"1\" height=\"1\" preserveAspectRatio=\"none\" transform=\"matrix({})\" xlink:href=\"data:image/png;base64,{}\"/>\n",
                    nums(&[tr.x - tl.x, tr.y - tl.y, bl.x - tl.x, bl.y - tl.y, tl.x, tl.y]), base64(&png));
            }
            Item::Path { segs, even_odd, fill, stroke } => {
                let d: String = segs.iter().map(|g| match g { Seg::Move(a) => format!("M{}", p(a)), Seg::Line(a) => format!("L{}", p(a)), Seg::Curve(a, b, c) => format!("C{} {} {}", p(a), p(b), p(c)), Seg::Close => "Z".into() }).collect();
                let part = |k: &str, v: f64| if v < 1.0 { format!(" {k}=\"{}\"", num(v)) } else { String::new() };
                let paint = match fill {
                    Paint::None => "none".into(),
                    Paint::Solid { rgb, opacity } => format!("#{:06X}\"{}", rgb & 0xFFFFFF, part("fill-opacity", *opacity)),
                    Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => {
                        grads += 1;
                        let (tag, at) = match fill {
                            Paint::Radial { center, r, .. } => ("radial", format!("cx=\"{}\" cy=\"{}\" r=\"{}\"", num(center.x), num(center.y), num(*r))),
                            Paint::Linear { from, to, .. } => ("linear", format!("x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"", num(from.x), num(from.y), num(to.x), num(to.y))),
                            _ => continue,
                        };
                        let stops: String = stops.iter().map(|s| format!("<stop offset=\"{}\" stop-color=\"#{:06X}\"{}/>", num(s.offset), s.rgb & 0xFFFFFF, part("stop-opacity", s.opacity))).collect();
                        s += &format!("<defs><{tag}Gradient id=\"g{grads}\" {at}>{stops}</{tag}Gradient></defs>\n");
                        format!("url(#g{grads})\"")
                    }
                };
                s += &format!("<path d=\"{d}\" fill=\"{paint}");
                if *fill == Paint::None { s.push('"'); } else { s += if *even_odd { " fill-rule=\"evenodd\"" } else { " fill-rule=\"nonzero\"" }; }
                if let Some(k) = stroke {
                    let _ = write!(s, " stroke=\"#{:06X}\" stroke-width=\"{}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\"{}", k.rgb & 0xFFFFFF, num(k.width),
                        ["butt", "round", "square"][k.cap.min(2) as usize], ["miter", "round", "bevel"][k.join.min(2) as usize], part("stroke-opacity", k.opacity));
                    if !k.dash.is_empty() { s += &format!(" stroke-dasharray=\"{}\"", nums(&k.dash)); }
                }
                s += "/>\n";
            }
        }
    }
    Ok(s + "</svg>\n")
}

// ---------- imagens ----------
/// As páginas pedidas (de 0), desenhadas pelo PDFium com fundo transparente (alfa pré-multiplicado). No máximo 100 milhões de pixels cada.
pub fn raster(d: &Drawing, pages: &[usize], dpi: f64) -> Res<Vec<Dib>> {
    let bytes = pdf(d)?;
    let a = Engine::get(None).map_err(Error::msg)?;
    let doc = Doc::open(&a, &bytes).map_err(|_| Error::msg("falha ao desenhar o PDF gerado"))?;
    Ok(pages.iter().filter_map(|i| {
        let p = doc.page(i32::try_from(*i).ok().filter(|i| *i < doc.pages())?)?;
        let (w, h) = p.size();
        let area = w as f64 * h as f64;
        let mut s = dpi / 72.0;
        if area * s * s > 100e6 { s = (100e6 / area).sqrt(); }
        let side = |v: f32| ((v as f64 * s).round() as u32).max(1);
        p.render(side(w), side(h), true)
    }).collect())
}

/// Porte do tests/cdr_tests.cpp.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formats::find, jobs, pdf_edit, text::temp_dir, vector_sink::{Collector, Prop, Props}, win::Com};
    use std::path::PathBuf;

    fn fixture(n: &str) -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(n) }
    /// Pixel em R, G, B, A.
    fn at(d: &Dib, x: usize, y: usize) -> [u8; 4] { let p = &d.pixels()[y * d.stride() + x * 4..]; [p[2], p[1], p[0], p[3]] }
    #[track_caller]
    fn near(d: &Dib, x: usize, y: usize, want: [u8; 3], tol: u8) { let p = at(d, x, y); assert!(p[3] > 200 && (0..3).all(|k| p[k].abs_diff(want[k]) <= tol), "({x},{y}) = {p:?}"); }

    #[test]
    fn numeros() {
        assert_eq!([num(-0.0001), num(10.0), num(1.5), num(0.0), num(-2.25), num(f64::NAN), num(100.0004)], ["0", "10", "1.5", "0", "-2.25", "0", "100"]);
        assert_eq!([base64(b""), base64(b"M"), base64(b"Ma"), base64(b"Man")], ["", "TQ==", "TWE=", "TWFu"]);
        assert!(is_cdr(Path::new("A.CDR")) && is_cdr(Path::new("a.cmx")) && !is_cdr(Path::new("a.pdf")));
    }
    #[test]
    fn arquivos_reais() {
        let _c = Com::sta();
        // quatro retângulos coloridos e uma moldura sem preenchimento
        let d = read(&fixture("fdo65220-2.cdr")).unwrap();
        assert!(d.pages.len() == 1 && d.pages[0].items.len() == 5 && (d.pages[0].w - 595.276).abs() < 0.01);
        let b = pdf(&d).unwrap();
        assert!(b.starts_with(b"%PDF-1.5") && b.ends_with(b"%%EOF\n"));
        let r = raster(&d, &[0, 7], 72.0).unwrap();
        assert_eq!(r.len(), 1);
        near(&r[0], 100, 140, [0, 0, 255], 10);
        near(&r[0], 100, 260, [255, 0, 0], 10);
        assert_eq!(at(&r[0], 300, 750)[3], 0);
        let s = svg(&d.pages[0]).unwrap();
        assert!(s.contains("fill=\"#0000FF\"") && s.contains("viewBox=\"0 0 595.276 841.89\""));
        // CMX: emblema com mais de cem objetos
        let x = read(&fixture("fdo63782-1.cmx")).unwrap();
        assert!(x.pages.len() == 1 && x.pages[0].items.len() > 100);
        let r = raster(&x, &[0], 144.0).unwrap();
        near(&r[0], 160, 120, [0, 56, 115], 20);
        near(&r[0], 220, 150, [0, 56, 115], 20);
    }
    #[test]
    fn malformados() {
        let _c = Com::sta();
        assert_eq!(read(&fixture("EDB-35217-1.cdr")).unwrap_err().to_string(), "versão do CorelDRAW não suportada"); // como no C++
        assert_eq!(read(Path::new("C:\\nao-existe.cdr")).unwrap_err().to_string(), "não foi possível ler o arquivo");
        assert!(vector_sink::parse(b"RIFF\0\0\0\0CDRxvrsn garbage garbage").is_err());
        assert!(matches!(vector_sink::parse(b"nada de CorelDRAW aqui"), Err(Fail::NotCorel)));
        for f in ["fdo65220-2.cdr", "fdo63782-1.cmx"] {
            let b = fs::read(fixture(f)).unwrap();
            for i in 1..24 { // truncado, e com bytes trocados
                let _ = vector_sink::parse(&b[..b.len() * i / 24]);
                let mut c = b.clone();
                for k in 0..8 { let p = (i * 7919 + k * 104_729) % c.len(); c[p] ^= 0x55 << (k % 3); }
                if let Ok(d) = vector_sink::parse(&c) { let _ = pdf(&d); let _ = svg(&d.pages[0]); }
            }
        }
    }

    fn props(l: &[(&str, &str)]) -> Props {
        // "12pt" = pontos, "50%" = por cento, número puro = polegadas, o resto = texto
        let own = l.iter().map(|(k, v)| {
            let (n, unit) = if let Some(n) = v.strip_suffix("pt") { (n, 2) } else if let Some(n) = v.strip_suffix('%') { (n, 1) } else { (*v, 0) };
            (k.to_string(), Prop { text: v.to_string(), num: n.parse().unwrap_or(0.0) / if unit == 1 { 100.0 } else { 1.0 }, unit })
        }).collect();
        Props { own, lists: Default::default() }
    }
    fn path(l: &[&[(&str, &str)]]) -> Props { Props { own: Default::default(), lists: [("svg:d".to_string(), l.iter().map(|p| props(p).own).collect())].into() } }
    fn node(a: &'static str, x: &'static str, y: &'static str) -> [(&'static str, &'static str); 3] { [("librevenge:path-action", a), ("svg:x", x), ("svg:y", y)] }

    /// O que a libcdr entrega: degradê, arco, texto e imagem.
    #[test]
    fn cena_sintetica() {
        let _c = Com::sta();
        let mut c = Collector::default();
        c.command(1, props(&[("svg:width", "3"), ("svg:height", "2")]));
        c.command(5, props(&[("draw:fill", "gradient"), ("draw:style", "linear"), ("draw:angle", "90"), ("draw:start-color", "#FF0000"), ("draw:end-color", "#0000FF"), ("draw:stroke", "none")]));
        c.command(10, path(&[&node("M", "0", "0"), &node("L", "3", "0"), &node("L", "3", "1"), &node("L", "0", "1"), &node("Z", "0", "0")]));
        c.command(5, props(&[("draw:fill", "solid"), ("draw:fill-color", "#FFCC00"), ("draw:stroke", "solid"), ("svg:stroke-color", "#000000"), ("svg:stroke-width", "0")]));
        let mut arc = node("A", "2.75", "1.5").to_vec(); // semicírculo de raio 0,25" em (2,5", 1,5")
        arc.extend([("svg:rx", "0.25"), ("svg:ry", "0.25"), ("librevenge:large-arc", "0"), ("librevenge:sweep", "1")]);
        c.command(10, path(&[&node("M", "2.25", "1.5"), &arc, &node("Z", "0", "0")]));
        c.command(12, props(&[("svg:x", "0.1"), ("svg:y", "1.6"), ("svg:width", "0"), ("svg:height", "0")]));
        c.command(14, props(&[("fo:text-align", "left")]));
        c.command(16, props(&[("style:font-name", "Fonte Que Nao Existe"), ("fo:font-size", "36pt"), ("fo:color", "#00AA00")]));
        c.command(17, props(&[("texto", "HHH")]));
        c.command(13, Props::default());
        // BMP 2x2 (vermelho, verde / azul, branco), 0,5" x 0,5" em (1", 1,2")
        let mut bmp = b"BM".to_vec();
        for v in [70u32, 0, 54, 40, 2, 2, 1 | 24 << 16, 0, 16, 2835, 2835, 0, 0] { bmp.extend(v.to_le_bytes()); }
        bmp.extend([255, 0, 0, 255, 255, 255, 0, 0, 0, 0, 255, 0, 255, 0, 0, 0]);
        let bmp = base64(&bmp);
        c.command(11, props(&[("svg:x", "1"), ("svg:y", "1.2"), ("svg:width", "0.5"), ("svg:height", "0.5"), ("office:binary-data", &bmp)]));
        c.command(2, Props::default());
        c.command(6, props(&[("svg:x", "1"), ("svg:y", "1"), ("svg:width", "1"), ("svg:height", "1")])); // fora da página: ignorado
        let d = c.drawing;
        let it = &d.pages[0].items;
        assert!(d.pages.len() == 1 && it.len() == 4, "{}", it.len());
        assert!(matches!(&it[0], Item::Path { fill: Paint::Linear { .. }, stroke: None, .. }) && matches!(&it[1], Item::Path { stroke: Some(s), .. } if s.width == 0.25));
        assert!(matches!(&it[2], Item::Path { segs, even_odd: false, .. } if segs.len() > 6), "texto em curvas com a fonte reserva");
        let r = raster(&d, &[0], 72.0).unwrap().remove(0);
        near(&r, 4, 36, [255, 0, 0], 25);
        near(&r, 212, 36, [0, 0, 255], 25);
        // sweep=1 no SVG (y para baixo) vai no sentido horário: da esquerda passa por cima
        near(&r, 180, 100, [255, 204, 0], 10);
        near(&r, 170, 104, [255, 204, 0], 10);
        assert!(at(&r, 180, 116)[3] == 0 && at(&r, 180, 88)[3] == 0);
        for (x, y, c) in [(76, 92, [255, 0, 0]), (101, 92, [0, 255, 0]), (76, 116, [0, 0, 255]), (101, 116, [255; 3])] { near(&r, x, y, c, 30); }
        let green = (85..116).flat_map(|y| (7..70).map(move |x| (x, y))).filter(|(x, y)| { let p = at(&r, *x, *y); p[3] > 200 && p[0] < 30 && p[1].abs_diff(170) < 30 && p[2] < 30 }).count();
        assert!(green > 150, "{green}");
        let s = svg(&d.pages[0]).unwrap();
        assert!(s.contains("<linearGradient") && s.contains("data:image/png;base64,"));
    }
    #[test]
    fn estilos_e_transparencia() {
        let mut c = Collector::default();
        c.command(3, props(&[("librevenge:master-page-name", "m")]));
        c.command(6, props(&[("svg:x", "0"), ("svg:y", "0"), ("svg:width", "72pt"), ("svg:height", "1440")]));
        c.command(4, Props::default());
        c.command(1, props(&[("librevenge:master-page-name", "m")]));
        c.command(5, props(&[("draw:fill", "gradient"), ("draw:style", "radial"), ("draw:opacity", "0.5"), ("draw:start-color", "#010203"), ("draw:end-color", "#FFFFFF"), ("draw:border", "20%"), ("draw:angle", "1e300"),
            ("draw:stroke", "dash"), ("svg:stroke-width", "2pt"), ("draw:dots1", "2"), ("draw:dots1-length", "300%"), ("draw:distance", "4pt"), ("svg:stroke-linecap", "round"), ("svg:stroke-opacity", "0.25")]));
        c.command(7, props(&[("svg:cx", "1"), ("svg:cy", "1"), ("svg:rx", "1"), ("svg:ry", "0.5")]));
        let p = &c.drawing.pages[0];
        assert_eq!((p.w, p.h, p.items.len()), (612.0, 792.0, 2)); // o conteúdo da página mestra vem junto
        let Item::Path { fill: Paint::Radial { stops, r, .. }, stroke: Some(k), .. } = &p.items[1] else { panic!() };
        assert_eq!((stops[0].rgb, stops[1].rgb, stops[0].opacity, *r), (0xFFFFFF, 0x010203, 0.5, 0.8));
        assert_eq!((&k.dash[..], k.cap, k.join), (&[6.0, 4.0, 6.0, 4.0][..], 1, 0));
        let s = svg(p).unwrap();
        for k in ["r=\"0.8\"", "stop-opacity=\"0.5\"", "stroke-dasharray=\"6 4 6 4\"", "stroke-opacity=\"0.25\""] { assert!(s.contains(k), "{k}: {s}"); }
        let b = pdf(&c.drawing).unwrap();
        assert!(find(&b, b"/ca 0.5 /CA 1").is_some() && find(&b, b"/ca 1 /CA 0.25").is_some() && find(&b, b"/ShadingType 3").is_some());
    }

    /// O caminho do menu circular: PDF vetorial, PNG, SVG e PDF de dois arquivos.
    #[test]
    fn tarefas() {
        let _c = Com::sta();
        let dir = temp_dir().join(format!("vizu-cdr-jobs-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.cdr"), dir.join("b.cmx"));
        fs::copy(fixture("fdo65220-2.cdr"), &a).unwrap();
        fs::copy(fixture("fdo63782-1.cmx"), &b).unwrap();
        let run = |l: &[PathBuf], format| { let r = jobs::run(l, &jobs::Job { format, dpi: 72, ..Default::default() }, &mut |_, _| {}); assert!(r.failed == 0 && r.outputs.len() == 1, "{r:?}"); r.outputs[0].clone() };
        let one = std::slice::from_ref(&a);
        let p = run(one, ops::Format::Pdf);
        let made = fs::read(&p).unwrap();
        assert!(p == dir.join("a.pdf") && find(&made, b"/Producer (Vizu)").is_some() && find(&made, b"/Subtype /Image").is_none(), "vetor, não imagem");
        assert_eq!(run(one, ops::Format::Png), dir.join("a.png"));
        assert_eq!(run(one, ops::Format::Svg), dir.join("a.svg"));
        let m = run(&[a.clone(), b], ops::Format::Pdf);
        assert!(m == dir.join("a (+1).pdf") && pdf_edit::File::load(&m).unwrap().page_count() == 2);
        assert!(!fs::read_dir(&dir).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().starts_with("~vizu-")));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Uso manual, para comparar com o C++: grava <VIZU_CDR_SAIDA>\<nome>.pdf e .svg de cada amostra.
    #[test]
    fn compara() {
        let _c = Com::sta();
        let Some(out) = std::env::var_os("VIZU_CDR_SAIDA").map(PathBuf::from) else { return };
        for f in ["fdo65220-2.cdr", "fdo63782-1.cmx"] {
            let d = read(&fixture(f)).unwrap();
            fs::write(out.join(format!("{f}.pdf")), pdf(&d).unwrap()).unwrap();
            fs::write(out.join(format!("{f}.svg")), svg(&d.pages[0]).unwrap()).unwrap();
        }
    }
}

//! Decodificadores (PSD, AI, INDD, SVG, RAW, Affinity, paletas...), usados pelo Vizu.exe e pela DesignThumbs.dll.
//! Arquivo corrompido nunca derruba o Vizu nem o Explorer: toda falha vira "não deu para ler".
mod embedded;
pub(crate) mod inflate;
pub(crate) mod psd;
pub(crate) mod raster;

use crate::{dib::Dib, error::{Error, Res}, i18n::t, palette_font::{self, Swatch}, pdf, tf};
use embedded::*;
use windows::{core::w, Win32::{Foundation::*, Graphics::Gdi::*, System::Com::*}};

/// Tratadas como miniatura e decodificadas direto pelo Vizu.
pub const EXTENSIONS: &[&str] = &[
    ".psd", ".psb", ".ai", ".indd", ".indt", ".eps", ".epsf", ".epsi", ".svg", ".svgz",
    ".cdr", ".af", ".afdesign", ".afphoto", ".afpub", ".xd", ".sketch", ".kra", ".ora", ".procreate",
    ".ase", ".aco", // paletas de cor
    // câmeras: usa o JPEG de preview embutido no RAW
    ".cr2", ".cr3", ".crw", ".nef", ".nrw", ".arw", ".srf", ".sr2", ".dng", ".raf", ".orf",
    ".rw2", ".rwl", ".pef", ".srw", ".3fr", ".erf", ".kdc", ".mrw", ".mef", ".iiq",
];
const RAW_FROM: usize = 22; // os RAW são o fim da lista acima
/// Só painel de visualização e prévia: as miniaturas de PDF ficam com o Edge/Acrobat e as de fonte com o Windows.
pub const PREVIEW_ONLY: &[&str] = &[".pdf", ".ttf", ".otf", ".ttc"];

pub fn in_list(ext: &str, list: &[&str]) -> bool { list.iter().any(|x| ext.eq_ignore_ascii_case(x)) }
pub fn is_font_ext(e: &str) -> bool { in_list(e, &PREVIEW_ONLY[1..]) }
pub fn is_palette_ext(e: &str) -> bool { in_list(e, &[".ase", ".aco"]) }
pub fn has_thumbnail(e: &str) -> bool { in_list(e, EXTENSIONS) }
pub fn handles(e: &str) -> bool { has_thumbnail(e) || in_list(e, PREVIEW_ONLY) }
pub fn is_raw(e: &str) -> bool { in_list(e, &EXTENSIONS[RAW_FROM..]) }

/// O que a tecla I da prévia mostra.
#[derive(Debug, Clone, Default)]
pub struct Info {
    /// Pixels nativos (0 = desconhecido).
    pub w: u32, pub h: u32,
    pub dpi: f64,
    /// Bits por canal.
    pub bits: u32,
    pub color: String, pub app: String, pub page_size: String, pub camera: String, pub note: String,
    /// Tamanho físico da página, se conhecido.
    pub page_wmm: f64, pub page_hmm: f64,
    pub pages: u32,
    pub fonts: Vec<String>, pub font_families: Vec<String>,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct PsdHeader { pub psb: bool, pub channels: u32, pub h: u32, pub w: u32, pub depth: u32, pub mode: u32 }
/// `alpha`: tem transparência de verdade. `pages`: total de páginas (1 quando não se aplica).
#[derive(Debug)]
pub struct Rendered { pub dib: Dib, pub alpha: bool, pub pages: u32 }

// ---------- utilidades ----------
pub(crate) fn unreadable() -> Error { Error::msg(t("não foi possível ler o arquivo", "could not read the file", "no se pudo leer el archivo")) }

/// Cabe em `cx` sem ampliar.
pub(crate) fn fit_size(w: u32, h: u32, cx: u32) -> (u32, u32) {
    let part = |a: u32, b: u32| (a as u64 * cx as u64 / b as u64).max(1) as u32;
    if w <= cx && h <= cx { (w, h) } else if w >= h { (cx, part(h, w)) } else { (part(w, h), cx) }
}
/// Até 8 bytes, o mais significativo primeiro.
pub(crate) fn be(b: &[u8]) -> u64 { b.iter().fold(0, |v, c| v << 8 | *c as u64) }
pub(crate) fn le(b: &[u8]) -> u64 { b.iter().rev().fold(0, |v, c| v << 8 | *c as u64) }

/// `n` cópias de `v`; None sem memória (o tamanho veio de um arquivo).
pub(crate) fn vec_of<T: Clone>(n: u64, v: T) -> Option<Vec<T>> {
    let n = usize::try_from(n).ok()?;
    let mut o = Vec::new();
    o.try_reserve_exact(n).ok()?;
    o.resize(n, v);
    Some(o)
}
pub(crate) fn stream_size(s: &IStream) -> u64 {
    let mut st = STATSTG::default();
    unsafe { s.Stat(&mut st, STATFLAG_NONAME) }.map_or(0, |_| st.cbSize)
}
/// Exatamente `n` bytes a partir de `off`, ou None.
pub(crate) fn read_at(s: &IStream, off: u64, n: u64) -> Option<Vec<u8>> {
    let end = off.checked_add(n)?;
    if end > i64::MAX as u64 || n > 1 << 20 && end > stream_size(s) { return None; } // não pede memória que o arquivo não tem
    let n = n as usize;
    let mut v = Vec::<u8>::new();
    v.try_reserve_exact(n).ok()?;
    unsafe {
        s.Seek(off as i64, STREAM_SEEK_SET, None).ok()?;
        while v.len() < n {
            let ask = (n - v.len()).min(1 << 24) as u32;
            let mut got = 0;
            if s.Read(v.as_mut_ptr().add(v.len()) as _, ask, Some(&mut got)).is_err() || got == 0 || got > ask { return None; }
            v.set_len(v.len() + got as usize);
        }
    }
    Some(v)
}
/// Número de `n` bytes (até 8), big-endian.
pub(crate) fn read_be(s: &IStream, off: u64, n: usize) -> Option<u64> { read_at(s, off, n as u64).map(|b| be(&b)) }
/// O começo do arquivo, até `limit` bytes. None se vazio ou maior que 2 GB.
pub(crate) fn read_head(s: &IStream, limit: u64) -> Option<Vec<u8>> {
    let size = stream_size(s);
    if size == 0 || size > 1 << 31 { return None; }
    read_at(s, 0, size.min(limit))
}
pub(crate) fn memchr(b: &[u8], c: u8) -> Option<usize> {
    extern "C" { fn memchr(p: *const u8, c: i32, n: usize) -> *const u8; }
    let p = unsafe { memchr(b.as_ptr(), c as i32, b.len()) }; // a do sistema: os arquivos têm centenas de MB
    (!p.is_null()).then(|| p as usize - b.as_ptr() as usize)
}
pub(crate) fn find(b: &[u8], needle: &[u8]) -> Option<usize> {
    let last = b.len().checked_sub(needle.len())?;
    let mut i = 0;
    while i <= last {
        i += memchr(&b[i..=last], needle[0])?;
        if b[i..].starts_with(needle) { return Some(i); }
        i += 1;
    }
    None
}
/// Como o `strtod`: o número no começo do texto e quantos bytes ele ocupa.
pub(crate) fn float_prefix(s: &str) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let start = b.iter().position(|c| !(c.is_ascii_whitespace() || *c == 11))?;
    let mut i = start + matches!(at(start), b'+' | b'-') as usize;
    let digits = |i: &mut usize| { let a = *i; while at(*i).is_ascii_digit() { *i += 1; } *i - a };
    let mut n = digits(&mut i);
    if at(i) == b'.' { i += 1; n += digits(&mut i); }
    if n == 0 { return None; }
    if at(i) | 32 == b'e' {
        let mut j = i + 1 + matches!(at(i + 1), b'+' | b'-') as usize;
        if digits(&mut j) > 0 { i = j; }
    }
    Some((s[start..i].parse().ok()?, i))
}
pub(crate) fn atof(s: &str) -> f64 { float_prefix(s).map_or(0.0, |v| v.0) }
pub(crate) fn atoi(s: &str) -> i32 {
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\x0B');
    let d = s.strip_prefix(['+', '-']).unwrap_or(s);
    let n = d.bytes().take_while(u8::is_ascii_digit).fold(0i32, |n, c| n.saturating_mul(10).saturating_add((c - b'0') as i32));
    if s.starts_with('-') { -n } else { n }
}
/// Até `max` números separados por espaço, parando no primeiro que não for (sscanf("%f %f ...")).
pub(crate) fn scan_floats(mut s: &str, max: usize) -> Vec<f64> {
    let mut v = vec![];
    while v.len() < max { let Some((x, n)) = float_prefix(s) else { break }; v.push(x); s = &s[n..]; }
    v
}
/// `%g` do C: 6 algarismos significativos, sem zeros à direita.
pub(crate) fn fmt_g(v: f64) -> String {
    if v == 0.0 || !v.is_finite() { return format!("{v}"); }
    let e = format!("{v:.5e}");
    let (m, x) = e.split_once('e').unwrap_or((&e, "0"));
    let x: i32 = x.parse().unwrap_or(0);
    let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() };
    if (-4..6).contains(&x) { trim(&format!("{v:.*}", (5 - x) as usize)) } else { format!("{}e{}{:02}", trim(m), if x < 0 { '-' } else { '+' }, x.abs()) }
}

/// Nenhum panic de arquivo malfeito passa daqui (o C++ faz o mesmo com catch).
fn guard<T>(f: impl FnOnce() -> Res<T>) -> Res<T> { std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(unreadable())) }
fn magic(s: &IStream) -> [u8; 16] {
    let mut m = [0; 16];
    unsafe { if s.Seek(0, STREAM_SEEK_SET, None).is_ok() { let _ = s.Read(m.as_mut_ptr() as _, 16, None); } }
    m
}
fn is_pdf_like(m: &[u8; 16], ext: &str) -> bool { m.starts_with(b"%PDF") && in_list(ext, &[".pdf", ".ai"]) }
fn is_indd(b: &[u8]) -> bool { b.len() > 16 && b.starts_with(&[0x06, 0x06, 0xED, 0xF5]) }

/// Página de InDesign sem prévia salva: folha cinza-clara no tamanho da 1ª página com o motivo e como resolver.
fn missing_preview_page(first: &[u8], cx: u32, page: u32, total: u32, saved: usize) -> Res<Dib> {
    let (mut w, mut h) = raster::decode_wic(first, cx, 1).map_or((cx, cx * 1414 / 1000), |(d, _)| (d.w, d.ht));
    if w < 200 { h = h * 200 / w.max(1); w = 200; }
    let mut d = Dib::new(w, h).ok_or_else(unreadable)?;
    d.pixels_mut().chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0xEE, 0xEE, 0xEE, 255]));
    let msg = tf!((
        "Página {} de {}\n\nO InDesign salvou a prévia só das {} primeiras páginas.\n\nPara ver todas: no InDesign, Preferências › Manipulação de arquivos › Salvar imagens de visualização com documentos › Páginas: Todas as páginas. Depois salve o arquivo de novo.",
        "Page {} of {}\n\nInDesign saved a preview of only the first {} pages.\n\nTo see them all: in InDesign, Preferences › File Handling › Save Preview Images with Documents › Pages: All Pages. Then save the file again.",
        "Página {} de {}\n\nInDesign guardó la vista previa solo de las {} primeras páginas.\n\nPara verlas todas: en InDesign, Preferencias › Gestión de archivos › Guardar imágenes de previsualización con documentos › Páginas: Todas las páginas. Luego guarda el archivo de nuevo."),
        page + 1, total, saved);
    let mut text: Vec<u16> = msg.encode_utf16().collect();
    unsafe {
        let m = raster::MemDc::new(&d);
        let f = CreateFontW(-(w as i32 / 26).max(12), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let old = SelectObject(m.dc, f.into());
        SetBkMode(m.dc, TRANSPARENT);
        SetTextColor(m.dc, COLORREF(0x574F4A));
        let mut r = RECT { left: (w / 10) as i32, top: 0, right: (w - w / 10) as i32, bottom: h as i32 };
        let mut size = r;
        DrawTextW(m.dc, &mut text, &mut size, DT_CENTER | DT_WORDBREAK | DT_CALCRECT);
        let th = size.bottom - size.top;
        r.top = (h as i32 - th) / 2;
        r.bottom = r.top + th;
        DrawTextW(m.dc, &mut text, &mut r, DT_CENTER | DT_WORDBREAK);
        SelectObject(m.dc, old);
        let _ = DeleteObject(f.into());
    }
    d.pixels_mut().chunks_exact_mut(4).for_each(|p| p[3] = 255); // o GDI zera o alfa do que escreve
    Ok(d)
}

/// Imagem com lado maior até `cx`. `page` começa em 0; `hq` = prévia e conversão (a miniatura usa false).
/// `ext` pode vir vazia: o conteúdo decide.
pub fn render(s: &IStream, ext: &str, cx: u32, page: u32, hq: bool) -> Res<Rendered> { guard(|| render_unchecked(s, ext, cx, page, hq)) }
fn render_unchecked(s: &IStream, ext: &str, cx: u32, page: u32, hq: bool) -> Res<Rendered> {
    let one = |dib| Ok(Rendered { dib, alpha: false, pages: 1 });
    let decoded = |img: Option<Vec<u8>>| raster::decode_wic(&img.ok_or_else(unreadable)?, cx, 1).map(|(dib, alpha)| Rendered { dib, alpha, pages: 1 });
    let m = magic(s);
    if is_pdf_like(&m, ext) && (hq || in_list(ext, &[".pdf"])) {
        if let Ok((dib, pages)) = pdf::render(s, cx, page) { return Ok(Rendered { dib, alpha: false, pages }); }
    }
    if is_palette_ext(ext) { return one(palette_font::render_palette(&read_palette(s, ext)?, cx)?); }
    if is_font_ext(ext) || ext.is_empty() && palette_font::is_font_magic(&m) { return one(palette_font::render_font(&read_head(s, 64 << 20).ok_or_else(unreadable)?, cx)?); }
    if m.starts_with(b"8BPS") {
        if !psd::has_real_composite(s) { // composta em branco: monta pelas camadas; senão, a miniatura embutida
            if let Some(d) = psd::from_layers(s, cx) { return one(d); }
            if let Ok(d) = psd::embedded_thumb(s, cx) { return one(d); }
        }
        return one(psd::composite(s, cx).or_else(|_| psd::embedded_thumb(s, cx))?);
    }
    if is_raw(ext) || ext.is_empty() && raw_magic(&m) {
        let (b, js, tags) = raw_preview(s).ok_or_else(unreadable)?;
        let o = if tags.orientation != 0 { tags.orientation } else { js.exif.orientation };
        let jpg = &b[js.off..js.off + js.len];
        return one(raster::decode_wic(jpg, cx, o).or_else(|_| raster::decode_wic(jpg, cx, 1))?.0);
    }
    if m.starts_with(b"PK\x03\x04") { return decoded(zip_preview(s)); }
    if is_affinity(&m) { return decoded(affinity_preview(s)); }

    let mut b = read_head(s, 512 << 20).filter(|b| b.len() >= 8).ok_or_else(unreadable)?;
    if b.starts_with(&[0xC5, 0xD0, 0xD3, 0xC6]) && b.len() >= 30 { // EPS com cabeçalho binário: prévia TIFF ou WMF
        let part = |o: usize| { let (at, n) = (le(&b[o..o + 4]) as usize, le(&b[o + 4..o + 8]) as usize); b.get(at..at + n).filter(|p| !p.is_empty()) };
        if let Some(Ok((d, _))) = part(20).map(|p| raster::decode_wic(p, cx, 1)) { return one(d); }
        if let Some(Ok(d)) = part(12).map(|p| raster::wmf(p, cx)) { return one(d); }
    }
    if b.starts_with(&[0x1F, 0x8B]) { b = inflate::gunzip(&b).ok_or_else(unreadable)?; } // SVGZ
    let list = xmp_pages(&b);
    if let Some(first) = list.first() {
        // O InDesign só guarda prévia das páginas escolhidas nas preferências (padrão: as 2 primeiras).
        // O total vem de xmpTPg:NPages; as páginas sem prévia viram um aviso no tamanho da página.
        let mut pages = list.len() as u32;
        if list.len() > 1 || is_indd(&b) {
            let n = xmp_values(&b, "xmpTPg:NPages").last().map_or(0, |v| atoi(v));
            if n > pages as i32 && n < 100_000 { pages = n as u32; }
        }
        let page = page.min(pages - 1);
        let r = match list.get(page as usize) { None => return missing_preview_page(first, cx, page, pages, list.len()).map(|dib| Rendered { dib, alpha: false, pages }), Some(j) => raster::decode_wic(j, cx, 1) };
        if let Ok((dib, _)) = r { return Ok(Rendered { dib, alpha: false, pages }); }
    }
    if let Some(d) = raster::epsi(&b, cx) { return one(d); }
    if raster::looks_like_svg(&b) { return Ok(Rendered { dib: raster::svg(&b, cx)?, alpha: true, pages: 1 }); }
    Err(unreadable())
}

// ---------- informações ----------
fn xmp_info(b: &[u8], i: &mut Info) {
    let last = |n: &str| xmp_values(b, n).pop().unwrap_or_default();
    if i.app.is_empty() { i.app = last("xmp:CreatorTool"); }
    let np = last("xmpTPg:NPages");
    if !np.is_empty() { i.pages = atoi(&np).max(0) as u32; }
    let (sw, sh, su) = (last("stDim:w"), last("stDim:h"), last("stDim:unit"));
    if !sw.is_empty() && !sh.is_empty() {
        let (w, h) = (atof(&sw), atof(&sh));
        let k = match su.as_str() { "Points" => 25.4 / 72.0, "Inches" => 25.4, "Millimeters" => 1.0, "Centimeters" => 10.0, _ => 0.0 };
        if k > 0.0 { set_page_mm(i, w * k, h * k); } else { i.page_size = format!("{w:.0} × {h:.0} {su}"); }
    }
    let (fam, face, name) = (xmp_values(b, "stFnt:fontFamily"), xmp_values(b, "stFnt:fontFace"), xmp_values(b, "stFnt:fontName"));
    let with_face = !fam.is_empty() && face.len() == fam.len();
    for (k, family) in (if fam.is_empty() { &name } else { &fam }).iter().enumerate() {
        let label = if with_face && face[k] != "Regular" { format!("{family} {}", face[k]) } else { family.clone() };
        if !i.fonts.contains(&label) { i.fonts.push(label); i.font_families.push(family.clone()); }
    }
}
fn set_page_mm(i: &mut Info, w: f64, h: f64) { (i.page_wmm, i.page_hmm) = (w, h); i.page_size = format!("{w:.0} × {h:.0} mm"); }

/// O que der para saber do arquivo; campos vazios = desconhecido.
pub fn get_info(s: &IStream, ext: &str) -> Res<Info> { guard(|| Ok(info_unchecked(s, ext))) }
fn info_unchecked(s: &IStream, ext: &str) -> Info {
    let mut i = Info::default();
    let m = magic(s);
    let embedded = || t("preview embutido", "embedded preview", "vista previa incrustada").to_string();
    if let Some(ph) = psd::header(s) {
        (i.w, i.h, i.bits) = (ph.w, ph.h, ph.depth);
        i.color = match ph.mode {
            0 => "Bitmap", 1 => t("Escala de cinza", "Grayscale", "Escala de grises"), 2 => t("Indexado", "Indexed", "Indexado"), 3 => "RGB", 4 => "CMYK",
            7 => t("Multicanal", "Multichannel", "Multicanal"), 8 => "Duotone", 9 => "Lab", _ => "",
        }.into();
        if let Some(res) = psd::resources(s) {
            if let Some(r) = psd::resource(&res, 1005).filter(|r| r.len() >= 16) {
                let d = be(&r[..4]) as f64 / 65536.0;
                i.dpi = if be(&r[4..6]) == 2 { d * 2.54 } else { d }; // px/cm -> dpi
            }
            if let Some(x) = psd::resource(&res, 1060) { xmp_info(x, &mut i); }
        }
    } else if is_raw(ext) || ext.is_empty() && raw_magic(&m) {
        if let Some((_, js, tags)) = raw_preview(s) {
            let o = if tags.orientation != 0 { tags.orientation } else { js.exif.orientation };
            (i.w, i.h) = if (5..=8).contains(&o) { (js.h, js.w) } else { (js.w, js.h) };
            let or = |a: String, b: String| if a.is_empty() { b } else { a };
            let (make, model) = (or(tags.make, js.exif.make), or(tags.model, js.exif.model));
            i.camera = if make.is_empty() || !model.is_empty() && model.starts_with(&make) { model } else { format!("{make} {model}") }; // "Canon Canon EOS R5"
            i.note = embedded();
        }
    } else if is_palette_ext(ext) {
        if let Ok(sw) = read_palette(s, ext) { i.page_size = tf!(("{} cores", "{} colors", "{} colores"), sw.len()); }
        i.note = t("clique numa cor para copiar o HEX", "click a color to copy its HEX", "haz clic en un color para copiar el HEX").into();
    } else if is_font_ext(ext) {
        if let Some(f) = read_head(s, 64 << 20).and_then(|b| palette_font::FontFile::open(&b).ok()) {
            i.page_size = if f.style.is_empty() { f.family.clone() } else { format!("{} {}", f.family, f.style) };
            i.note = tf!(("{} glifos", "{} glyphs", "{} glifos"), f.glyphs);
            i.fonts.push(f.family.clone());
            i.font_families.push(f.family.clone());
        }
    } else if is_pdf_like(&m, ext) { // páginas e tamanho físico pelo leitor de PDF
        if let Ok(d) = pdf::Document::open(s) {
            i.pages = d.pages();
            if let Ok((w, h)) = d.page_size(0) { set_page_mm(&mut i, w as f64 / 96.0 * 25.4, h as f64 / 96.0 * 25.4); }
        }
        if let Some(b) = read_head(s, 256 << 20) { // fontes e programa (XMP), sem sobrescrever o que o PDF informou
            let mut x = Info::default();
            xmp_info(&b, &mut x);
            (i.app, i.fonts, i.font_families) = (x.app, x.fonts, x.font_families);
        }
    } else if is_affinity(&m) || m.starts_with(b"PK\x03\x04") { // o tamanho é o da miniatura, não o do documento: não informa
        let aff = is_affinity(&m);
        if let Some(Ok((_, _, dpi))) = (if aff { affinity_preview(s) } else { zip_preview(s) }).map(|img| raster::wic_info(&img)) { i.dpi = dpi; }
        if aff { i.app = "Affinity".into(); }
        i.note = if aff { t("miniatura do Affinity", "Affinity thumbnail", "miniatura de Affinity").into() } else { embedded() };
    } else if let Some(mut b) = read_head(s, 512 << 20) {
        if b.starts_with(&[0x1F, 0x8B]) { if let Some(svg) = inflate::gunzip(&b) { b = svg; } }
        xmp_info(&b, &mut i);
        if i.app.is_empty() && i.page_size.is_empty() && raster::looks_like_svg(&b) {
            if let Some((w, h)) = raster::svg_size(&b) {
                let (w, h) = (w as f64, h as f64);
                (i.page_wmm, i.page_hmm) = (w / 96.0 * 25.4, h / 96.0 * 25.4); // unidades do SVG = px a 96 dpi
                i.page_size = format!("{} × {}", fmt_g(w), fmt_g(h));
                i.note = t("vetor", "vector", "vector").into();
            }
        }
    }
    i
}
pub fn read_psd_header(s: &IStream) -> Res<PsdHeader> { psd::header(s).ok_or_else(unreadable) }
pub fn psd_has_real_composite(s: &IStream) -> Res<bool> { guard(|| Ok(psd::has_real_composite(s))) }
/// Imagem montada pelas camadas visíveis.
pub fn psd_layers(s: &IStream, cx: u32) -> Res<Dib> { guard(|| psd::from_layers(s, cx).ok_or_else(unreadable)) }
/// Cores de um .ase ou .aco; nunca vazia.
pub fn read_palette(s: &IStream, ext: &str) -> Res<Vec<Swatch>> {
    let b = read_head(s, 16 << 20).ok_or_else(unreadable)?;
    let sw = if in_list(ext, &[".ase"]) { palette_font::parse_ase(&b) } else { palette_font::parse_aco(&b) };
    if sw.is_empty() { Err(unreadable()) } else { Ok(sw) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listas() {
        assert!(is_raw(".CR2") && !is_raw(".aco") && is_palette_ext(".ase") && handles(".pdf") && !has_thumbnail(".pdf") && is_font_ext(".TTF") && !is_font_ext(".pdf"));
        assert_eq!(EXTENSIONS.len() - RAW_FROM, 21);
    }

    // ---------- tests/format_tests.cpp ----------
    use crate::win::Com;
    use windows::Win32::UI::Shell::SHCreateMemStream;
    fn stream(b: &[u8]) -> IStream { unsafe { SHCreateMemStream(Some(b)) }.unwrap() }
    fn go(b: &[u8], ext: &str) -> Res<Rendered> { render(&stream(b), ext, 256, 0, false) }
    /// Cabeçalho (8 bits, RGB) + as três seções vazias + tipo de compressão.
    fn psd(channels: u16, h: u32, w: u32, compression: u16) -> Vec<u8> {
        let mut b = b"8BPS\0\x01\0\0\0\0\0\0".to_vec();
        b.extend(channels.to_be_bytes()); b.extend(h.to_be_bytes()); b.extend(w.to_be_bytes()); b.extend([0, 8, 0, 3]);
        b.extend([0; 12]); b.extend(compression.to_be_bytes());
        b
    }
    /// PSD 2 x 2 salvo com "Maximizar compatibilidade" desligado: composta toda branca, hasRealMergedData = 0 (resource
    /// 1057) e uma camada vermelha sem compressão cobrindo tudo.
    fn psd_no_composite() -> Vec<u8> {
        let mut b = psd(3, 2, 2, 0);
        b.truncate(30);
        let mut section = |v: &[u8]| { b.extend((v.len() as u32).to_be_bytes()); b.extend(v); };
        section(b"8BIM\x04\x21\0\0\0\0\0\x05\0\0\0\x01\0\0");
        let mut li = vec![0, 1];
        for v in [0u32, 0, 2, 2] { li.extend(v.to_be_bytes()); }
        li.extend([0, 4]);
        for id in [-1i16, 0, 1, 2] { li.extend(id.to_be_bytes()); li.extend([0, 0, 0, 6]); }
        li.extend(b"8BIMnorm\xFF\0\0\0\0\0\0\x0C"); li.extend([0; 12]);
        for v in [255, 255, 0, 0] { li.extend([0, 0]); li.extend([v; 4]); }
        let mut lm = (li.len() as u32).to_be_bytes().to_vec();
        lm.extend(li); lm.extend([0; 4]);
        section(&lm);
        b.extend([0, 0]); b.extend([255; 12]);
        b
    }
    #[test]
    fn psd_bom_e_corrompido() {
        let _c = Com::sta();
        let mut good = psd(3, 2, 2, 0);
        good.extend((0..12).map(|i| i * 20u8));
        let r = go(&good, ".psd").unwrap();
        assert_eq!(r.dib.pixels(), [160, 80, 0, 255, 180, 100, 20, 255, 200, 120, 40, 255, 220, 140, 60, 255]);
        let p = psd_no_composite();
        assert!(!psd_has_real_composite(&stream(&p)).unwrap() && psd_has_real_composite(&stream(&good)).unwrap());
        assert_eq!(go(&p, ".psd").unwrap().dib.pixels(), [0, 0, 255, 255].repeat(4)); // a camada, não o branco
        // canal extra = seleção salva (preta), sem contagem negativa de camadas: não é transparência, não sai branco
        let mut sel = psd(4, 1, 1, 0);
        sel.extend([200, 10, 10, 0]);
        assert_eq!(go(&sel, ".psd").unwrap().dib.pixels(), [10, 10, 200, 255]);
        // tamanhos absurdos e linha comprimida que diz ter 64 KB: falha, sem pedir memória
        for (b, extra) in [(psd(3, u32::MAX, 1, 0), 0), (psd(3, 1, u32::MAX, 1), 0), (psd(3, 300_000, 300_000, 1), 0), (psd(3, 1, 1, 1), 6)] {
            let mut b = b;
            b.extend(vec![0xFF; extra]);
            assert!(go(&b, ".psd").is_err());
        }
        for b in [good, p] {
            for n in 0..b.len() { let s = stream(&b[..n]); let _ = render(&s, ".psd", 256, 0, true); let _ = get_info(&s, ".psd"); }
            for i in 0..b.len() { for v in [0xFF, 0x7F, 0] { let mut x = b.clone(); x[i] = v; let _ = go(&x, ".psd"); } }
        }
    }
    fn zip(comp_size: u32, name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut b = b"PK\x03\x04".to_vec();
        b.resize(30, 0);
        b.extend(data);
        let at = b.len() as u32;
        let mut e = b"PK\x01\x02".to_vec();
        e.resize(46, 0);
        e[20..24].copy_from_slice(&comp_size.to_le_bytes());
        e[24..28].copy_from_slice(&(data.len() as u32).to_le_bytes());
        e[28] = name.len() as u8;
        e.extend(name);
        b.extend(&e);
        b.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0"); b.extend((e.len() as u32).to_le_bytes()); b.extend(at.to_le_bytes()); b.extend([0, 0]);
        b
    }
    #[test]
    fn previa_no_zip() {
        let _c = Com::sta();
        let mut d = Dib::new(2, 1).unwrap();
        d.pixels_mut().copy_from_slice(&[1, 2, 3, 255, 0, 0, 0, 0]);
        let png = crate::ops::encoded(&d, crate::ops::Format::Png, 1.0, 0.0).unwrap();
        let z = zip(png.len() as u32, b"QuickLook/Preview.PNG", &png);
        let r = go(&z, ".sketch").unwrap();
        assert!(r.alpha && r.dib.pixels() == d.pixels());
        let i = get_info(&stream(&z), ".sketch").unwrap();
        assert!(i.w == 0 && !i.note.is_empty());
        assert!(zip_preview(&stream(&zip(u32::MAX, b"preview.png", &png))).is_none()); // diz ocupar 4 GB comprimidos
        for n in 0..z.len() { let _ = go(&z[..n], ".xd"); }
        for i in 0..z.len() { let mut x = z.clone(); x[i] = 0xFF; let _ = go(&x, ".xd"); }
        // Affinity: PNG depois da marca
        let mut a = vec![0, 0xFF, 0x4B, 0x41];
        a.resize(80, 1); a.extend(b"Thmb1234"); a.extend(&png); a.extend([0; 9]);
        assert_eq!(go(&a, ".af").unwrap().dib.pixels(), d.pixels());
        for n in 0..a.len() - 9 { assert!(go(&a[..n], ".af").is_err()); }
    }
    #[test]
    fn indd_com_paginas_sem_previa() {
        let _c = Com::sta();
        let mut d = Dib::new(40, 60).unwrap();
        d.pixels_mut().chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 255, 255]));
        let jpg = crate::ops::encoded(&d, crate::ops::Format::Jpg, 0.9, 0.0).unwrap();
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let b64: String = jpg.chunks(3).flat_map(|c| { let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; (0..=c.len()).map(move |i| A[(v >> (18 - 6 * i) & 63) as usize] as char) }).collect();
        let mut b = vec![0x06, 0x06, 0xED, 0xF5];
        b.resize(20, 0);
        b.extend(format!("<x xmpTPg:NPages=\"3\" stDim:w=\"210\" stDim:h=\"297.4\" stDim:unit=\"Millimeters\" stFnt:fontFamily=\"Inter\" stFnt:fontFace=\"Bold\"/><xmp:PageInfo><xmpGImg:image>{b64}</xmpGImg:image></xmp:PageInfo>").bytes());
        let s = stream(&b);
        let r = render(&s, ".indd", 256, 0, true).unwrap();
        assert_eq!((r.pages, r.dib.w, r.dib.ht), (3, 40, 60));
        let r = render(&s, ".indd", 256, 9, true).unwrap(); // aviso no lugar da página
        assert_eq!((r.pages, r.dib.w, r.dib.ht, &r.dib.pixels()[..4]), (3, 200, 300, &[0xEE, 0xEE, 0xEE, 255][..]));
        assert!(r.dib.pixels().chunks_exact(4).any(|p| p[0] < 0xA0 && p[3] == 255), "sem texto");
        let i = get_info(&s, ".indd").unwrap();
        assert_eq!((i.pages, i.page_size.as_str(), i.fonts, i.font_families), (3, "210 × 297 mm", vec!["Inter Bold".to_string()], vec!["Inter".to_string()]));
    }
    #[test]
    fn numeros() {
        assert_eq!([1234567.0, 0.0001, 0.00001234, 20.0, 12.3456789, 100000.0, 999999.5].map(fmt_g), ["1.23457e+06", "0.0001", "1.234e-05", "20", "12.3457", "100000", "1e+06"]);
        assert_eq!([" -12x", "+7", "x", "99999999999"].map(atoi), [-12, 7, 0, i32::MAX]);
        assert_eq!(scan_floats("0 0,5 3", 4), [0.0, 0.0]);
        assert_eq!(scan_floats(" 1.5e2px", 4), [150.0]);
        assert_eq!((fit_size(10, 5, 20), fit_size(4000, 1, 100), fit_size(3, 9, 3)), ((10, 5), (100, 1), (1, 3)));
        assert_eq!((find(b"aab", b"ab"), find(b"a", b"ab"), find(b"", b"x")), (Some(1), None, None));
    }
    #[test]
    fn svg_simples() {
        let _c = Com::sta();
        let b = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#ff0000"/></svg>"##;
        let i = get_info(&stream(b), ".svg").unwrap();
        assert_eq!((i.page_size.as_str(), (i.page_wmm * 100.0) as i32), ("40 × 20", 1058));
        match go(b, ".svg") {
            Ok(r) => assert_eq!((r.dib.w, r.dib.ht, r.alpha, &r.dib.pixels()[..4]), (256, 128, true, &[0, 0, 255, 255][..])),
            Err(e) => eprintln!("SVG pelo Direct2D não testado aqui: {e}"), // o wine não tem ID2D1SvgDocument
        }
    }
}

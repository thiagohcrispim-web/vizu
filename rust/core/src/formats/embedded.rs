//! Imagens guardadas dentro de outros arquivos: JPEG dos RAW, PNG do Affinity, prévias em ZIP e XMP (AI, INDD, EPS).
use super::{be, find, memchr, inflate::inflate, le, read_at, read_head, stream_size};
use windows::Win32::System::Com::IStream;

// ---------- TIFF / EXIF (orientação e câmera) ----------
#[derive(Debug, Clone, Default)]
pub struct TiffTags { pub orientation: u32, pub make: String, pub model: String }

fn parse_tiff(p: &[u8], t: &mut TiffTags) {
    if p.len() < 8 || !matches!(&p[..2], b"II" | b"MM") { return; }
    let little = p[0] == b'I';
    let rd = |o: usize, k: usize| p.get(o..o + k).map_or(0, |b| if little { le(b) } else { be(b) } as usize);
    let ifd = rd(4, 4);
    for i in 0..rd(ifd, 2).min(512) {
        let e = ifd + 2 + i * 12;
        let (tag, kind, count) = (rd(e, 2), rd(e + 2, 2), rd(e + 4, 4));
        if tag == 0x112 { t.orientation = rd(e + 8, 2) as u32; }
        if matches!(tag, 0x10F | 0x110) && kind == 2 && count < 256 {
            let off = if count <= 4 { e + 8 } else { rd(e + 8, 4) };
            if let Some(v) = p.get(off..off + count) {
                let v = &v[..v.iter().position(|c| *c == 0).unwrap_or(count)];
                let v = String::from_utf8_lossy(v).trim_end_matches(' ').to_string();
                *(if tag == 0x10F { &mut t.make } else { &mut t.model }) = v;
            }
        }
    }
}

// ---------- JPEG embutido (RAW de câmera) ----------
#[derive(Debug, Clone, Default)]
pub struct JpegSpan { pub off: usize, pub len: usize, pub w: u32, pub h: u32, pub exif: TiffTags }

/// JPEG comum ou progressivo que começa em `p` (FFD8), com o tamanho dele.
fn parse_jpeg(p: &[u8]) -> Option<JpegSpan> {
    let mut js = JpegSpan::default();
    let (mut i, mut sof) = (2, false);
    while i + 4 <= p.len() {
        if p[i] != 0xFF { return None; }
        let m = p[i + 1];
        match m {
            0xFF => { i += 1; continue; }
            0xD9 => { js.len = i + 2; return sof.then_some(js); }
            0xD0..=0xD7 | 0x01 => { i += 2; continue; }
            _ => {}
        }
        let l = be(&p[i + 2..i + 4]) as usize;
        if l < 2 || i + 2 + l > p.len() { return None; }
        if matches!(m, 0xC0..=0xCF) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            if m > 0xC2 { return None; } // sem perdas (dados do RAW): o WIC não decodifica
            if l >= 7 { js.h = be(&p[i + 5..i + 7]) as u32; js.w = be(&p[i + 7..i + 9]) as u32; sof = js.w > 0 && js.h > 0; }
        }
        if m == 0xE1 && l > 8 && p[i + 4..].starts_with(b"Exif\0\0") { parse_tiff(&p[i + 10..i + 2 + l], &mut js.exif); }
        i += 2 + l;
        if m == 0xDA { // dados comprimidos até o próximo marcador
            loop {
                i += memchr(&p[i..], 0xFF)?;
                match *p.get(i + 1)? { 0 | 0xD0..=0xD7 => i += 2, _ => break }
            }
        }
    }
    None
}
fn largest_jpeg(b: &[u8]) -> Option<JpegSpan> {
    let mut best: Option<JpegSpan> = None;
    let mut pos = 0;
    while pos + 4 < b.len() {
        let Some(i) = memchr(&b[pos..b.len() - 3], 0xFF) else { break };
        pos += i;
        if b[pos + 1..].starts_with(&[0xD8, 0xFF]) {
            if let Some(mut js) = parse_jpeg(&b[pos..]) {
                js.off = pos;
                pos += js.len;
                if js.w >= 160 && js.w as u64 * js.h as u64 > best.as_ref().map_or(0, |b| b.w as u64 * b.h as u64) { best = Some(js); }
                continue;
            }
        }
        pos += 1;
    }
    best
}
pub fn raw_magic(m: &[u8; 16]) -> bool { matches!(&m[..2], b"II" | b"MM") || m[4..].starts_with(b"ftypcrx") || m.starts_with(b"FUJIFILM") }

/// Lê o começo do arquivo (onde quase sempre fica a prévia); se não achar, lê tudo.
pub fn raw_preview(s: &IStream) -> Option<(Vec<u8>, JpegSpan, TiffTags)> {
    let mut b = read_head(s, 24 << 20)?;
    let mut js = largest_jpeg(&b);
    if js.as_ref().is_none_or(|j| j.w < 1000) && stream_size(s) > b.len() as u64 {
        b = read_head(s, 1 << 31)?;
        js = largest_jpeg(&b);
    }
    let js = js?;
    let mut t = TiffTags::default();
    if b.len() > 8 && matches!(&b[..2], b"II" | b"MM") { parse_tiff(&b, &mut t); }
    else if let Some(c) = find(&b[..b.len().min(1 << 20)], b"CMT1") { parse_tiff(&b[c + 4..], &mut t); } // CR3
    Some((b, js, t))
}

// ---------- Affinity (.af da Canva; .afdesign/.afphoto/.afpub) ----------
// Começa com 00 FF 4B 41 e guarda a miniatura como um PNG logo depois da marca "Thmb" (no fim do arquivo, cerca de 512 px
// no lado maior). O documento em si é proprietário: só a miniatura é lida.
pub fn is_affinity(m: &[u8; 16]) -> bool { m.starts_with(&[0, 0xFF, 0x4B, 0x41]) }
pub fn affinity_preview(s: &IStream) -> Option<Vec<u8>> {
    let size = stream_size(s);
    if size < 64 { return None; }
    let n = size.min(64 << 20); // só a cauda
    let b = read_at(s, size - n, n)?;
    for t in (4..b.len()).rev() {
        if &b[t - 4..t] != b"Thmb" { continue; }
        let Some(p) = find(&b[t..b.len().min(t + 256)], b"\x89PNG\r\n\x1A\n") else { continue };
        let (p, mut q) = (t + p, t + p + 8);
        while q + 12 <= b.len() { // blocos do PNG até o IEND
            let len = be(&b[q..q + 4]) as usize;
            if q + 12 + len > b.len() { return None; }
            let end = &b[q + 4..q + 8] == b"IEND";
            q += 12 + len;
            if end { return Some(b[p..q].to_vec()); }
        }
        return None;
    }
    None
}

// ---------- ZIP: CDR, XD, Sketch, Krita, OpenRaster, Procreate ----------
/// Todos guardam uma prévia dentro do pacote: lê só o diretório e essa entrada.
pub fn zip_preview(s: &IStream) -> Option<Vec<u8>> {
    let size = stream_size(s);
    if size < 22 { return None; }
    let tail_len = size.min(66000);
    let tail = read_at(s, size - tail_len, tail_len)?;
    let e = &tail[(0..=tail.len() - 22).rev().find(|i| tail[*i..].starts_with(b"PK\x05\x06"))?..];
    let (count, cd_size, cd_off) = (le(&e[10..12]), le(&e[12..16]), le(&e[16..20]));
    if cd_size > 64 << 20 || cd_off + cd_size > size { return None; }
    let cd = read_at(s, cd_off, cd_size)?;

    struct Entry { off: u64, comp: u64, raw: u64, method: u64, score: u32 }
    let mut best: Option<Entry> = None;
    let mut p = 0;
    for _ in 0..count {
        let Some(h) = cd.get(p..p + 46).filter(|h| h.starts_with(b"PK\x01\x02")) else { break };
        let g = |o: usize, n: usize| le(&h[o..o + n]);
        let name_len = g(28, 2) as usize;
        let Some(name) = cd.get(p + 46..p + 46 + name_len) else { break };
        let name = name.to_ascii_lowercase();
        p += 46 + name_len + (g(30, 2) + g(32, 2)) as usize;
        if ![&b".png"[..], b".jpg", b".jpeg", b".bmp"].iter().any(|e| name.ends_with(e)) { continue; }
        let has = |n: &[u8]| find(&name, n).is_some();
        let score = if has(b"mergedimage") { 3 } else if has(b"preview") { 2 } else if has(b"thumb") || has(b"quicklook") { 1 } else { continue };
        let x = Entry { off: g(42, 4), comp: g(20, 4), raw: g(24, 4), method: g(10, 2), score };
        if !matches!(x.method, 0 | 8) || x.raw > 256 << 20 { continue; }
        if best.as_ref().is_none_or(|b| (score, x.raw) > (b.score, b.raw)) { best = Some(x); }
    }
    let x = best.filter(|b| b.comp <= size)?;
    let lh = read_at(s, x.off, 30).filter(|h| h.starts_with(b"PK\x03\x04"))?;
    let comp = read_at(s, x.off + 30 + le(&lh[26..28]) + le(&lh[28..30]), x.comp)?;
    if x.method == 0 { return Some(comp); }
    let mut img = vec![];
    inflate(&comp, x.raw as usize + 1024, &mut img).then_some(img)
}

// ---------- XMP: AI / INDD / EPS ----------
struct XmpImage { pos: usize, jpg: Vec<u8>, complete: bool }

fn xmp_images(b: &[u8]) -> Vec<XmpImage> {
    const TAG: &[u8] = b"xmpGImg:image";
    let mut list = vec![];
    let mut i = 0;
    while let Some(k) = find(&b[i..], TAG) {
        let pos = i + k;
        i = pos + TAG.len();
        match (b.get(i), b.get(i + 1)) {
            (Some(b'>'), _) => i += 1,       // <xmpGImg:image>...</xmpGImg:image>
            (Some(b'='), Some(_)) => i += 2, // xmpGImg:image="..."
            _ => continue,
        }
        let (mut jpg, mut acc, mut bits) = (vec![], 0u32, 0);
        while i < b.len() && !matches!(b[i], b'<' | b'"') {
            if b[i] == b'&' { while i < b.len() && b[i] != b';' { i += 1; } i += 1; continue; } // &#xA;
            let v = match b[i] { c @ b'A'..=b'Z' => c - b'A', c @ b'a'..=b'z' => c - b'a' + 26, c @ b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => { i += 1; continue; } };
            i += 1;
            acc = acc << 6 | v as u32;
            bits += 6;
            if bits >= 8 { bits -= 8; jpg.push((acc >> bits) as u8); }
        }
        i = i.min(b.len());
        while jpg.last() == Some(&0) { jpg.pop(); }
        let complete = jpg.len() > 4 && jpg.starts_with(&[0xFF, 0xD8]) && jpg.ends_with(&[0xFF, 0xD9]);
        if !jpg.is_empty() { list.push(XmpImage { pos, jpg, complete }); }
    }
    list
}
/// Miniaturas por página (o INDD salva uma por página em xmp:PageInfo) ou a melhor miniatura única.
pub fn xmp_pages(b: &[u8]) -> Vec<Vec<u8>> {
    let imgs = xmp_images(b);
    // Arquivos salvos várias vezes guardam cópias antigas: vale o último bloco PageInfo completo.
    let (mut blocks, mut i) = (vec![], 0);
    while let Some(a) = find(&b[i..], b"<xmp:PageInfo") {
        let Some(z) = find(&b[i + a..], b"</xmp:PageInfo>") else { break };
        blocks.push(i + a..i + a + z);
        i += a + z + 1;
    }
    for r in blocks.iter().rev() {
        let inside: Vec<_> = imgs.iter().filter(|m| m.pos > r.start && r.contains(&m.pos)).collect();
        if !inside.is_empty() && inside.iter().all(|m| m.complete) { return inside.iter().map(|m| m.jpg.clone()).collect(); }
    }
    let mut best: Option<XmpImage> = None;
    for m in imgs { if best.as_ref().is_none_or(|b| (m.complete, m.jpg.len()) > (b.complete, b.jpg.len())) { best = Some(m); } }
    best.map(|m| m.jpg).into_iter().collect()
}

/// Todos os valores de uma propriedade XMP, em forma de elemento ou de atributo.
pub fn xmp_values(b: &[u8], name: &str) -> Vec<String> {
    let (mut out, mut i) = (vec![], 0);
    while let Some(k) = find(&b[i..], name.as_bytes()) {
        let at = i + k;
        i = at + name.len();
        if at == 0 || !matches!(b[at - 1], b'<' | b' ' | b'\t' | b'\n' | b'\r') { continue; }
        let close = match (b.get(i), b.get(i + 1)) {
            (Some(b'>'), _) => { i += 1; b'<' }
            (Some(b'='), Some(q @ (b'"' | b'\''))) => { i += 2; *q }
            _ => continue,
        };
        let raw = &b[i..b.len().min(i + 1024)];
        let raw = &raw[..raw.iter().position(|c| *c == close).unwrap_or(raw.len())];
        i += raw.len();
        let mut v = String::from_utf8_lossy(raw).into_owned();
        for (from, to) in [("&amp;", "&"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'")] {
            while v.contains(from) { v = v.replace(from, to); }
        }
        if !v.is_empty() && !v.contains('<') { out.push(v); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xmp() {
        let b = br#"<x xmp:CreatorTool="Adobe &amp; Cia"> <xmp:CreatorTool>B</xmp:CreatorTool> zxmp:CreatorTool="n" <xmp:CreatorTool><rdf></xmp:CreatorTool><xmp:CreatorTool"#;
        assert_eq!(xmp_values(b, "xmp:CreatorTool"), ["Adobe & Cia", "B"]);
        // /9j/2Q== é FFD8FFD9 (curto demais para ser completo); /9gA/9k= é FFD800FFD9
        let b = b"<xmp:PageInfo><xmpGImg:image>/9gA&#xA;/9k=</xmpGImg:image><xmpGImg:image>/9gA/9k=</xmpGImg:image></xmp:PageInfo><xmp:PageInfo><xmpGImg:image>/9j/2Q==</xmpGImg:image></xmp:PageInfo>";
        assert_eq!(xmp_pages(b), [[0xFF, 0xD8, 0, 0xFF, 0xD9]; 2]);
        for n in 0..b.len() { xmp_pages(&b[..n]); xmp_values(&b[..n], "xmpGImg:image"); }
        assert_eq!(xmp_pages(b"xmpGImg:image=\"AAEC\" xmpGImg:image=\"AA==\""), [[0, 1, 2]]);
    }
    #[test]
    fn jpeg_dentro_do_raw() {
        let jpg = |w: u16| { let mut v = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 8, 8, 0, 100]; v.extend(w.to_be_bytes()); v.extend([0, 0xFF, 0xDA, 0, 2, 1, 2, 0xFF, 0, 3, 0xFF, 0xD9]); v };
        let mut b = b"II*\0lixo\xFF\xD8\xFF\xC3".to_vec();
        b.extend(jpg(200)); b.extend(jpg(300)); b.extend(jpg(100));
        let j = largest_jpeg(&b).unwrap();
        assert_eq!((j.w, j.h, &b[j.off..j.off + j.len]), (300, 100, &jpg(300)[..]));
        for n in 0..b.len() { largest_jpeg(&b[..n]); }
        // IFD com orientação e fabricante, nas duas ordens de bytes
        let mut t = TiffTags::default();
        parse_tiff(b"II*\0\x08\0\0\0\x02\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\x0F\x01\x02\0\x04\0\0\0Ab \0", &mut t);
        assert_eq!((t.orientation, t.make.as_str()), (6, "Ab"));
        let mut t = TiffTags::default();
        parse_tiff(b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x08\0\0", &mut t);
        assert_eq!(t.orientation, 8);
        parse_tiff(b"II*\0\xFF\xFF\xFF\xFF", &mut t);
    }
}

//! Ferramentas de designer: camadas do PSD e paletas (HEX/CSS, ASE e ACO).
use crate::{dib::Dib, error::Res, formats::{be, inflate::inflate, psd::{self, packbits, unpredict}, read_at, read_be, unreadable, vec_of, PsdHeader}, palette_font::Swatch};
use std::collections::HashMap;
use windows::Win32::System::Com::IStream;

#[derive(Debug)]
pub struct Layer { pub name: String, pub top: i32, pub left: i32, pub bottom: i32, pub right: i32, pub hidden: bool, pub dib: Dib }

/// Um canal de camada (sem compressão, RLE, ZIP, ZIP com predição) em 8 bits por pixel.
fn channel(p: &[u8], w: usize, h: usize, ph: &PsdHeader) -> Option<Vec<u8>> {
    let (comp, p) = (be(p.get(..2)?), &p[2..]);
    let bpc = ph.depth as usize / 8;
    let row = w * bpc;
    let need = row * h;
    let mut raw = vec![];
    match comp {
        0 => raw = p[..p.len().min(need)].to_vec(),
        1 => { // PackBits, com a tabela de tamanhos das linhas
            let cb = if ph.psb { 4 } else { 2 };
            let counts = p.get(..h * cb)?;
            raw = vec_of(need as u64, 0u8)?;
            let mut at = h * cb;
            for (r, n) in raw.chunks_exact_mut(row).zip(counts.chunks_exact(cb)) {
                let n = be(n) as usize;
                packbits(p.get(at..at + n)?, r);
                at += n;
            }
        }
        2 | 3 => {
            if !inflate(p.get(2..)?, need + 64, &mut raw) && raw.len() < need { return None; }
            if comp == 3 { raw.chunks_exact_mut(row).take(h).for_each(|r| unpredict(r, bpc)); }
        }
        _ => return None,
    }
    // o byte alto; o que faltar fica zerado
    let mut out: Vec<u8> = raw.into_iter().step_by(bpc).take(w * h).collect();
    out.resize(w * h, 0);
    Some(out)
}

/// Todas as camadas com pixels (grupos e camadas de ajuste ficam de fora). A primeira é a de baixo no Photoshop.
pub fn psd_layers(s: &IStream) -> Res<Vec<Layer>> {
    let v = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| layers(s))).ok().flatten().unwrap_or_default();
    if v.is_empty() { Err(unreadable()) } else { Ok(v) }
}
struct Rec { name: String, t: i32, l: i32, b: i32, r: i32, hidden: bool, skip: bool, ch: Vec<(i16, u64)> }
fn layers(s: &IStream) -> Option<Vec<Layer>> {
    let ph = psd::header(s).filter(|h| matches!(h.depth, 8 | 16) && matches!(h.mode, 1 | 3))?;
    let mut pos = 26u64;
    for _ in 0..2 { pos += 4 + read_be(s, pos, 4)?; } // modo de cor, resources
    let lb = if ph.psb { 8 } else { 4 };
    read_be(s, pos, lb).filter(|n| *n > 0)?;
    let len = read_be(s, pos + lb as u64, lb).filter(|n| *n > 0 && *n <= 1 << 31)?;
    let b = read_at(s, pos + 2 * lb as u64, len)?; // read_at não pede mais do que o arquivo tem
    let mut p = 0usize;
    let rd = |p: &mut usize, n: usize| { let v = b.get(*p..*p + n).map_or(0, be); *p += n; v };
    let count = (rd(&mut p, 2) as i16).unsigned_abs();
    let mut recs = vec![];
    for _ in 0..count {
        if p >= b.len() { break; }
        let [t, l, bo, r] = [0; 4].map(|_| rd(&mut p, 4) as i32);
        let mut ch = vec![];
        for _ in 0..rd(&mut p, 2) { if p >= b.len() { break; } ch.push((rd(&mut p, 2) as i16, rd(&mut p, lb))); }
        p += 10; // "8BIM", modo de mesclagem, opacidade, clipping
        let hidden = rd(&mut p, 1) & 2 != 0;
        p += 1;
        let extra = rd(&mut p, 4) as usize;
        let end = (p + extra).min(b.len()); // nunca além do buffer
        for _ in 0..2 { p += rd(&mut p, 4) as usize; } // máscara e faixas de mesclagem
        let nl = b.get(p).copied().unwrap_or(0) as usize; // nome (Pascal, alinhado a 4)
        let mut name = String::from_utf8_lossy(b.get(p + 1..p + 1 + nl).unwrap_or_default()).into_owned();
        p += (1 + nl + 3) & !3;
        let mut skip = false;
        while p + 12 <= end { // blocos adicionais: nome Unicode e marcadores de grupo
            let key = &b[p + 4..p + 8];
            let bl = be(&b[p + 8..p + 12]) as usize;
            p += 12;
            if let Some(n) = b.get(p..p + 4).filter(|_| bl >= 4).map(|v| be(v) as usize) {
                if key == b"luni" {
                    let rest = &b[p + 4..];
                    let w: Vec<u16> = rest.chunks_exact(2).take(n).map(|c| be(c) as u16).filter(|c| *c != 0).collect();
                    if !w.is_empty() { name = String::from_utf16_lossy(&w); }
                }
                if matches!(key, b"lsct" | b"lsdk") && (1..=3).contains(&n) { skip = true; }
            }
            p += (bl + 1) & !1;
        }
        p = end;
        recs.push(Rec { name, t, l, b: bo, r, hidden, skip, ch });
    }
    // dados dos canais, na mesma ordem das camadas
    let mut out = vec![];
    for r in recs {
        let side = |a: i32, b: i32| (b as i64 - a as i64).clamp(0, u32::MAX as i64) as usize;
        let (w, h) = (side(r.l, r.r), side(r.t, r.b));
        let mut planes = HashMap::new();
        for (id, n) in r.ch {
            let Some(data) = usize::try_from(n).ok().and_then(|n| b.get(p..p.checked_add(n)?)) else { return Some(out) }; // cortado: fica o que já saiu
            if !r.skip && w > 0 && h > 0 && w <= 30000 && h <= 30000 && (-1..=2).contains(&id) { if let Some(c) = channel(data, w, h, &ph) { planes.insert(id, c); } }
            p += data.len();
        }
        let Some(red) = planes.get(&0).filter(|_| !r.skip) else { continue };
        let Some(mut dib) = Dib::new(w as u32, h as u32) else { continue };
        let of = |id| if ph.mode == 1 { red } else { planes.get(&id).unwrap_or(red) };
        let (green, blue, alpha) = (of(1), of(2), planes.get(&-1));
        for (i, d) in dib.pixels_mut().chunks_exact_mut(4).enumerate() {
            let a = alpha.map_or(255, |a| a[i]);
            for (d, c) in d.iter_mut().zip([blue, green, red]) { *d = (c[i] as u32 * a as u32 / 255) as u8; }
            d[3] = a;
        }
        out.push(Layer { name: r.name, top: r.t, left: r.l, bottom: r.b, right: r.r, hidden: r.hidden, dib });
    }
    Some(out)
}

// ---------- paletas ----------
/// UTF-16 big-endian com o zero do fim.
fn utf16_z(s: &str) -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(u16::to_be_bytes).collect() }

pub fn write_aco(sw: &[Swatch]) -> Res<Vec<u8>> {
    let mut b = vec![];
    for ver in [1u16, 2] {
        for v in [ver, sw.len() as u16] { b.extend(v.to_be_bytes()); }
        for s in sw {
            for v in [0, s.r as u16 * 257, s.g as u16 * 257, s.b as u16 * 257, 0] { b.extend(v.to_be_bytes()); }
            if ver == 2 { let n = utf16_z(&s.name); b.extend([0, 0]); b.extend((n.len() as u32 / 2).to_be_bytes()); b.extend(n); }
        }
    }
    Ok(b)
}
pub fn write_ase(sw: &[Swatch]) -> Res<Vec<u8>> {
    let mut b = b"ASEF\0\x01\0\0".to_vec();
    b.extend((sw.len() as u32).to_be_bytes());
    for s in sw {
        let n = utf16_z(&if s.name.is_empty() { s.hex() } else { s.name.clone() });
        let mut body = (n.len() as u16 / 2).to_be_bytes().to_vec();
        body.extend(n);
        body.extend(b"RGB ");
        for v in [s.r, s.g, s.b] { body.extend((v as f32 / 255.0).to_be_bytes()); }
        body.extend([0, 2]); // cor normal
        b.extend([0, 1]);
        b.extend((body.len() as u32).to_be_bytes());
        b.extend(body);
    }
    Ok(b)
}
/// Lista de cores em texto: HEX, RGB e variáveis CSS.
pub fn palette_text(sw: &[Swatch], title: &str) -> Res<String> {
    let mut o = format!("\u{FEFF}/* {title} */\r\n\r\n");
    for s in sw { o += &format!("{}  rgb({}, {}, {})  {}\r\n", s.hex(), s.r, s.g, s.b, s.name); }
    o += "\r\n:root {\r\n";
    for (i, s) in sw.iter().enumerate() {
        // byte a byte, como o C++: letra acentuada vira hífen
        let (mut var, mut last) = (String::new(), None);
        for c in s.name.bytes() {
            let c = if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else if matches!(last, None | Some(b'-')) { 0 } else { b'-' };
            last = Some(c);
            if c != 0 { var.push(c as char); }
        }
        let var = match var.trim_end_matches('-') { "" => format!("cor-{}", i + 1), v => v.into() };
        o += &format!("  --{var}: {};\r\n", s.hex());
    }
    Ok(o + "}\r\n")
}
pub fn safe_name(n: &str) -> String {
    let s: String = n.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    match s.trim_end_matches([' ', '.']) { "" => "sem nome".into(), t => t.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::SHCreateMemStream;
    #[test]
    fn nomes() { assert_eq!(["a/b:c. ", " ..", "ok"].map(safe_name), ["a_b_c", "sem nome", "ok"]); }
    #[test]
    fn texto() {
        let sw = |n: &str| Swatch { name: n.into(), r: 255, g: 0, b: 16 };
        let t = palette_text(&[sw("Azul Real"), sw(""), sw("Pão 2")], "Marca").unwrap();
        assert_eq!(t, "\u{FEFF}/* Marca */\r\n\r\n#FF0010  rgb(255, 0, 16)  Azul Real\r\n#FF0010  rgb(255, 0, 16)  \r\n#FF0010  rgb(255, 0, 16)  Pão 2\r\n\r\n:root {\r\n  --azul-real: #FF0010;\r\n  --cor-2: #FF0010;\r\n  --p-o-2: #FF0010;\r\n}\r\n");
    }
    /// Duas camadas de 2 x 1 (uma oculta, com nome Unicode e RLE) e um marcador de grupo.
    fn psd() -> Vec<u8> {
        fn rec(name: &[u8], extra: &[u8], lens: [u32; 4], flags: u8, w: i32) -> Vec<u8> {
            let mut v = vec![];
            for x in [0, 0, if w > 0 { 1 } else { 0 }, w] { v.extend(i32::to_be_bytes(x)); }
            v.extend([0, 4]);
            for (id, n) in [-1i16, 0, 1, 2].into_iter().zip(lens) { v.extend(id.to_be_bytes()); v.extend(n.to_be_bytes()); }
            v.extend(b"8BIMnorm"); v.extend([255, 0, flags, 0]);
            let mut e = vec![0; 8];
            e.push(name.len() as u8); e.extend(name);
            while e.len() % 4 != 0 { e.push(0); }
            e.extend(extra);
            v.extend((e.len() as u32).to_be_bytes()); v.extend(e);
            v
        }
        let mut li = vec![0xFF, 0xFD]; // -3 camadas
        li.extend(rec(b"fundo", b"", [4; 4], 0, 2));
        li.extend(rec(b"g", b"8BIMlsct\0\0\0\x04\0\0\0\x03", [2; 4], 0, 0));
        li.extend(rec(b"x", b"8BIMluni\0\0\0\x08\0\0\0\x02\0\xC7\0a", [6; 4], 2, 2));
        for c in [[255, 128], [255, 0], [0, 255], [16, 16]] { li.extend([0, 0]); li.extend(c); }
        li.extend([0; 8]);
        for c in [255u8, 10, 20, 30] { li.extend([0, 1, 0, 2, 0xFF, c]); }
        let mut b = b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\0\x01\0\0\0\x02\0\x08\0\x03\0\0\0\0\0\0\0\0".to_vec();
        b.extend((li.len() as u32 + 8).to_be_bytes()); b.extend((li.len() as u32).to_be_bytes()); b.extend(&li); b.extend([0; 4]);
        b
    }
    #[test]
    fn camadas() {
        let b = psd();
        let get = |b: &[u8]| psd_layers(&unsafe { SHCreateMemStream(Some(b)) }.unwrap());
        let l = get(&b).unwrap();
        assert_eq!(l.iter().map(|l| (l.name.as_str(), l.hidden)).collect::<Vec<_>>(), [("fundo", false), ("Ça", true)]);
        assert_eq!(l[0].dib.pixels(), [16, 0, 255, 255, 8, 128, 0, 128]);
        assert_eq!(l[1].dib.pixels(), [30, 20, 10, 255, 30, 20, 10, 255]);
        for n in 1..b.len() { let _ = get(&b[..n]); }
        for i in 0..b.len() { let mut x = b.clone(); x[i] = 0xFF; let _ = get(&x); }
    }
}

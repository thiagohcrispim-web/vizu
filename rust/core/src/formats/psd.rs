//! PSD e PSB, lidos direto do stream com Seek: só os trechos necessários, mesmo em arquivos de centenas de MB ou em
//! unidades na nuvem (Google Drive, OneDrive).
use super::{be, fit_size, inflate::inflate, raster::decode_wic, read_at, read_be, unreadable, vec_of, PsdHeader};
use crate::{dib::Dib, error::Res};
use windows::Win32::System::Com::IStream;

const MAX_SIDE: u32 = 300_000; // limite do formato (PSB): arquivo corrompido não pede memória absurda

pub fn header(s: &IStream) -> Option<PsdHeader> {
    let h = read_at(s, 0, 26).filter(|h| h.starts_with(b"8BPS"))?;
    let g = |o: usize, n: usize| be(&h[o..o + n]) as u32;
    Some(PsdHeader { psb: g(4, 2) == 2, channels: g(12, 2), h: g(14, 4), w: g(18, 4), depth: g(22, 2), mode: g(24, 2) })
}
/// Canais de cor de cinza, RGB e CMYK; None nos outros modos.
fn color_channels(mode: u32) -> Option<usize> { match mode { 1 => Some(1), 3 => Some(3), 4 => Some(4), _ => None } }

/// Desfaz o PackBits; o que faltar fica zerado.
pub fn packbits(src: &[u8], dst: &mut [u8]) {
    dst.fill(0);
    let (mut i, mut o) = (0, 0);
    while i < src.len() && o < dst.len() {
        let k = src[i] as i8 as isize;
        i += 1;
        if k >= 0 {
            let n = (k as usize + 1).min(dst.len() - o).min(src.len() - i);
            dst[o..o + n].copy_from_slice(&src[i..i + n]);
            i += k as usize + 1;
            o += n;
        } else if k != -128 {
            let Some(v) = src.get(i) else { break };
            let n = ((1 - k) as usize).min(dst.len() - o);
            dst[o..o + n].fill(*v);
            i += 1;
            o += n;
        }
    }
}
/// Desfaz a predição por diferença do ZIP (compressão 3), linha a linha.
pub fn unpredict(row: &mut [u8], bpc: usize) {
    if bpc == 1 { for k in 1..row.len() { row[k] = row[k].wrapping_add(row[k - 1]); } }
    else if bpc == 2 {
        for k in (2..row.len().saturating_sub(1)).step_by(2) {
            let v = (be(&row[k..k + 2]) as u16).wrapping_add(be(&row[k - 2..k]) as u16);
            row[k..k + 2].copy_from_slice(&v.to_be_bytes());
        }
    }
}
/// PackBits nunca passa disso; mais é arquivo corrompido.
fn row_ok(n: usize, row_bytes: usize) -> bool { n <= row_bytes * 2 + 1024 }

/// Imagem composta (alta qualidade). Lê apenas as linhas necessárias.
pub fn composite(s: &IStream, cx: u32) -> Res<Dib> {
    let ph = header(s).ok_or_else(unreadable)?;
    let (w, h, need) = (ph.w, ph.h, color_channels(ph.mode).ok_or_else(unreadable)?);
    if !matches!(ph.depth, 8 | 16 | 32) || w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || ph.channels > 56 { return Err(unreadable()); }
    let rd = |pos: u64, n: usize| read_be(s, pos, n).ok_or_else(unreadable);
    let mut pos = 26u64;
    let mut merged_alpha = false; // o 1º canal extra só é transparência quando a contagem de camadas vem negativa
    for section in 0..3 { // modo de cor, resources, camadas
        let lb = if section == 2 && ph.psb { 8 } else { 4 };
        let len = rd(pos, lb)?;
        if section == 2 && len >= lb as u64 + 2 && read_be(s, pos + lb as u64, lb).is_some_and(|l| l >= 2) {
            merged_alpha = read_be(s, pos + 2 * lb as u64, 2).is_some_and(|n| (n as i16) < 0);
        }
        pos = pos.saturating_add(lb as u64).saturating_add(len);
    }
    let comp = rd(pos, 2)?;
    if comp > 1 { return Err(unreadable()); }
    pos += 2;
    if (ph.channels as usize) < need { return Err(unreadable()); }
    let alpha = ph.channels as usize > need && merged_alpha; // canais extras sem isso são seleções salvas ou cores especiais
    let used = need + alpha as usize;
    let bpc = ph.depth as usize / 8;
    let row_bytes = w as usize * bpc;
    let rows = used * h as usize;

    // posição e tamanho de cada linha de cada canal
    let row_at: Vec<(u64, usize)> = if comp == 0 { (0..rows).map(|i| (pos + (i * row_bytes) as u64, row_bytes)).collect() } else {
        let cb = if ph.psb { 4 } else { 2 };
        let counts = read_at(s, pos, (rows * cb) as u64).ok_or_else(unreadable)?;
        let mut data = pos + ph.channels as u64 * h as u64 * cb as u64;
        counts.chunks_exact(cb).map(|c| { let (at, n) = (data, be(c)); data += n; (at, n as usize) }).collect()
    };
    let (ow, oh) = fit_size(w, h, cx);
    let mut out = Dib::new(ow, oh).ok_or_else(unreadable)?;
    let mut row = vec![0u8; row_bytes];
    let mut plane = vec![0u8; used * ow as usize];
    let ow = ow as usize;
    for (y, line) in out.pixels_mut().chunks_exact_mut(ow * 4).enumerate() {
        let sy = (y as u64 * h as u64 / oh as u64) as usize;
        for c in 0..used {
            let (at, n) = row_at[c * h as usize + sy];
            if !row_ok(n, row_bytes) { return Err(unreadable()); }
            let src = read_at(s, at, n as u64).ok_or_else(unreadable)?;
            let data = if comp == 1 { packbits(&src, &mut row); &row } else { &src };
            for (x, v) in plane[c * ow..][..ow].iter_mut().enumerate() {
                let sx = (x as u64 * w as u64 / ow as u64) as usize * bpc;
                *v = if bpc == 4 { // 32 bits: float linear
                    let f = f32::from_bits(be(&data[sx..sx + 4]) as u32);
                    let f = if f < 0.0 { 0.0 } else if f > 1.0 { 1.0 } else { f };
                    (f.powf(1.0 / 2.2) * 255.0 + 0.5) as u8
                } else { data[sx] }; // o byte alto basta para miniatura
            }
        }
        for (x, d) in line.chunks_exact_mut(4).enumerate() {
            let p = |c: usize| plane[c * ow + x] as u32;
            let (r, g, b) = match need { 3 => (p(0), p(1), p(2)), 1 => (p(0), p(0), p(0)), _ => (p(0) * p(3) / 255, p(1) * p(3) / 255, p(2) * p(3) / 255) }; // CMYK do PSD é invertido (255 = sem tinta)
            let a = if alpha { p(need) } else { 255 };
            for (d, v) in d.iter_mut().zip([b, g, r]) { *d = ((v * a + 255 * (255 - a)) / 255) as u8; } // sobre branco
            d[3] = 255;
        }
    }
    Ok(out)
}

/// Bloco de image resources (pequeno: miniatura, resolução, XMP).
pub fn resources(s: &IStream) -> Option<Vec<u8>> {
    let cm = read_be(s, 26, 4)?;
    let len = read_be(s, 30 + cm, 4).filter(|l| *l <= 64 << 20)?;
    read_at(s, 34 + cm, len)
}
pub fn resource(res: &[u8], wanted: u32) -> Option<&[u8]> {
    let mut p = 0;
    while p + 12 <= res.len() {
        if &res[p..p + 4] != b"8BIM" { return None; }
        let id = be(&res[p + 4..p + 6]) as u32;
        p += 6;
        p += (res[p] as usize + 2) & !1;
        let len = be(res.get(p..p + 4)?) as usize;
        p += 4;
        let data = res.get(p..p.checked_add(len)?)?;
        if id == wanted { return Some(data); }
        p += (len + 1) & !1;
    }
    None
}
/// "Maximizar compatibilidade" desligado: o Photoshop grava a composta toda branca e marca hasRealMergedData = 0 no
/// resource 1057 (Version Info). Sem o resource, a composta vale.
pub fn has_real_composite(s: &IStream) -> bool {
    resources(s).as_deref().and_then(|r| resource(r, 1057)).is_none_or(|p| p.len() < 5 || p[4] != 0)
}
/// Miniatura JPEG embutida (resource 1036 ou 1033).
pub fn embedded_thumb(s: &IStream, cx: u32) -> Res<Dib> {
    let res = resources(s).ok_or_else(unreadable)?;
    let p = resource(&res, 1036).or_else(|| resource(&res, 1033)).filter(|p| p.len() > 28).ok_or_else(unreadable)?;
    Ok(decode_wic(&p[28..], cx, 1)?.0)
}

#[derive(Clone, Copy)]
struct Channel { id: i16, len: u64, off: u64 }
struct Lay { t: i32, l: i32, b: i32, r: i32, ch: Vec<Channel>, opacity: u8, flags: u8, sect: u32, hidden: bool }

/// As linhas de um canal de uma camada, decodificadas sob demanda.
enum Rows { Raw(u64), Packed(Vec<(u64, usize)>), Full(Vec<u8>) }
impl Rows {
    fn open(s: &IStream, ch: &Channel, row_bytes: usize, bpc: usize, lh: usize, psb: bool) -> Option<Self> {
        if ch.len < 2 { return None; }
        let need = row_bytes as u64 * lh as u64;
        match read_be(s, ch.off, 2)? {
            0 => (ch.len - 2 >= need).then_some(Self::Raw(ch.off + 2)),
            1 => {
                let cb = if psb { 4 } else { 2 };
                let mut at = ch.off + 2 + (lh * cb) as u64;
                Some(Self::Packed(read_at(s, ch.off + 2, (lh * cb) as u64)?.chunks_exact(cb).map(|c| { let (a, n) = (at, be(c)); at += n; (a, n as usize) }).collect()))
            }
            m @ (2 | 3) => { // ZIP (com predição em 3)
                if ch.len > 512 << 20 || need > 512 << 20 { return None; }
                let comp = read_at(s, ch.off + 2, ch.len - 2).filter(|c| c.len() >= 3)?;
                let mut full = vec![];
                if !inflate(&comp[2..], need as usize + 64, &mut full) || full.len() < need as usize { return None; }
                if m == 3 { for row in full.chunks_exact_mut(row_bytes).take(lh) { unpredict(row, bpc); } }
                Some(Self::Full(full))
            }
            _ => None,
        }
    }
    fn read(&self, s: &IStream, r: usize, dst: &mut Vec<u8>, row_bytes: usize) -> Option<()> {
        match self {
            Self::Raw(at) => *dst = read_at(s, at + (r * row_bytes) as u64, row_bytes as u64)?,
            Self::Full(f) => { dst.clear(); dst.extend_from_slice(&f[r * row_bytes..][..row_bytes]); }
            Self::Packed(rows) => {
                let (at, n) = rows[r];
                if !row_ok(n, row_bytes) { return None; }
                dst.resize(row_bytes, 0);
                packbits(&read_at(s, at, n as u64)?, dst);
            }
        }
        Some(())
    }
}

/// Sem composta: junta as camadas visíveis (modo normal, opacidade, grupos ocultos), em 8 ou 16 bits, RGB, cinza ou CMYK.
/// Efeitos e modos de mesclagem ficam de fora.
pub fn from_layers(s: &IStream, cx: u32) -> Option<Dib> {
    let ph = header(s)?;
    let (w, h, bpc, need) = (ph.w as i64, ph.h as i64, ph.depth as usize / 8, color_channels(ph.mode)?);
    if !matches!(bpc, 1 | 2) || w == 0 || h == 0 || ph.w > MAX_SIDE || ph.h > MAX_SIDE { return None; }
    let lb = if ph.psb { 8usize } else { 4 };
    let mut pos = 26u64;
    for _ in 0..2 { pos += 4 + read_be(s, pos, 4)?; }
    read_be(s, pos, lb).filter(|n| *n > 0)?;
    pos += lb as u64;
    let li = read_be(s, pos, lb).filter(|n| *n > 0)?;
    pos += lb as u64;
    let li_end = pos.saturating_add(li);
    let n = (read_be(s, pos, 2)? as i16).unsigned_abs() as usize;
    pos += 2;
    if n == 0 || n > 20000 { return None; }
    let mut ls: Vec<Lay> = vec![];
    for _ in 0..n {
        let hd = read_at(s, pos, 18)?;
        let int = |o: usize| be(&hd[o..o + 4]) as i32;
        let nch = be(&hd[16..18]);
        if nch > 56 { return None; }
        pos += 18;
        let mut ch = vec![];
        for _ in 0..nch {
            let c = read_at(s, pos, 2 + lb as u64)?;
            ch.push(Channel { id: be(&c[..2]) as i16, len: be(&c[2..]), off: 0 });
            pos += 2 + lb as u64;
        }
        let bl = read_at(s, pos, 16)?;
        let mut e = pos + 16;
        let end = e + be(&bl[12..16]);
        pos = end;
        // máscara, faixas de mesclagem, nome; depois os blocos de informação adicional
        for _ in 0..2 { e += 4 + read_be(s, e, 4)?; }
        e += (read_be(s, e, 1)? + 4) & !3;
        let mut sect = 0;
        while e + 12 <= end {
            let Some(ab) = read_at(s, e, 12).filter(|b| matches!(&b[..4], b"8BIM" | b"8B64")) else { break };
            let al = be(&ab[8..12]);
            if matches!(&ab[4..8], b"lsct" | b"lsdk") && al >= 4 { if let Some(t) = read_be(s, e + 12, 4) { sect = t as u32; } }
            e += 12 + ((al + 1) & !1);
        }
        ls.push(Lay { t: int(0), l: int(4), b: int(8), r: int(12), ch, opacity: bl[8], flags: bl[10], sect, hidden: false });
    }
    for c in ls.iter_mut().flat_map(|y| &mut y.ch) { c.off = pos; pos = pos.saturating_add(c.len); }
    if pos > li_end.saturating_add(16) { return None; }
    // Grupos: os registros vêm de baixo para cima; de cima para baixo, a abertura (1/2) traz a visibilidade e o fim é o 3.
    let mut open: Vec<usize> = vec![];
    for i in (0..n).rev() {
        match ls[i].sect { 1 | 2 => open.push(i), 3 => { open.pop(); } _ => {} }
        ls[i].hidden = ls[i].flags & 2 != 0 || open.iter().any(|g| *g != i && ls[*g].flags & 2 != 0);
    }
    let (ow, oh) = fit_size(ph.w, ph.h, cx);
    let mut out = Dib::new(ow, oh)?;
    let (ow, oh) = (ow as i64, oh as i64);
    let mut acc = vec_of((ow * oh) as u64, [0f32; 4])?; // RGB pré-multiplicado + alfa
    let mut any = false;
    for y in ls.iter().filter(|y| !y.hidden && y.sect == 0 && y.r > y.l && y.b > y.t && y.opacity > 0) {
        let (lw, lh) = (y.r as i64 - y.l as i64, y.b as i64 - y.t as i64);
        if lw > MAX_SIDE as i64 || lh > MAX_SIDE as i64 { continue; }
        let row_bytes = lw as usize * bpc;
        let chan = |id: i16| y.ch.iter().rfind(|c| c.id == id);
        let Some(mut chs) = (0..need).map(|c| chan(c as i16)).collect::<Option<Vec<_>>>() else { continue };
        chs.extend(chan(-1)); // transparência
        let range = |a: i32, b: i32, o: i64, full: i64| ((a as i64 * o / full).max(0), ((b as i64 * o + full - 1) / full).min(o));
        let ((y0, y1), (x0, x1)) = (range(y.t, y.b, oh, h), range(y.l, y.r, ow, w));
        if y0 >= y1 || x0 >= x1 { continue; }
        let Some(data) = chs.iter().map(|c| Rows::open(s, c, row_bytes, bpc, lh as usize, ph.psb)).collect::<Option<Vec<_>>>() else { continue };
        let mut rows = vec![vec![]; data.len()];
        let op = y.opacity as f32 / 255.0;
        'layer: for oy in y0..y1 {
            let sy = oy * h / oh - y.t as i64;
            if !(0..lh).contains(&sy) { continue; }
            for (d, r) in data.iter().zip(&mut rows) { if d.read(s, sy as usize, r, row_bytes).is_none() { break 'layer; } }
            for ox in x0..x1 {
                let sx = ox * w / ow - y.l as i64;
                if !(0..lw).contains(&sx) { continue; }
                let v = |c: usize| rows[c][sx as usize * bpc] as f32 / 255.0;
                let a = if rows.len() > need { v(need) } else { 1.0 } * op;
                let c = match need { 3 => [v(0), v(1), v(2)], 1 => [v(0); 3], _ => [v(0) * v(3), v(1) * v(3), v(2) * v(3)] }; // CMYK invertido
                let d = &mut acc[(oy * ow + ox) as usize];
                for k in 0..3 { d[k] = c[k] * a + d[k] * (1.0 - a); }
                d[3] = a + d[3] * (1.0 - a);
                any = true;
            }
        }
    }
    if !any { return None; }
    for (d, a) in out.pixels_mut().chunks_exact_mut(4).zip(&acc) { // sobre branco, como a composta
        for k in 0..3 { d[k] = ((a[2 - k] + (1.0 - a[3])) * 255.0 + 0.5).min(255.0) as u8; }
        d[3] = 255;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn packbits() {
        let mut d = [9; 6];
        super::packbits(&[1, 5, 6, 0xFE, 7, 0x80], &mut d);
        assert_eq!(d, [5, 6, 7, 7, 7, 0]);
        super::packbits(&[127, 1], &mut d);
        assert_eq!(d, [1, 0, 0, 0, 0, 0]);
        super::packbits(&[0x81], &mut d);
        assert_eq!(d, [0; 6]);
        let mut r = [0, 250, 0, 10, 1, 0];
        super::unpredict(&mut r, 2);
        assert_eq!(r, [0, 250, 1, 4, 2, 4]);
    }
}

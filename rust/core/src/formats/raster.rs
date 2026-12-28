//! De bytes para bitmap: WIC (JPEG, PNG, TIFF...), WMF e EPSI das prévias de EPS, e SVG pelo Direct2D (Windows 10 1703+).
use super::{find, fit_size, le, scan_floats, unreadable};
use crate::{canvas::{wic, PBGRA32}, dib::Dib, error::Res, ui::{d2d, target_props}};
use windows::{core::{w, Interface}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Gdi::*, Imaging::*}, UI::Shell::SHCreateMemStream}};

/// Imagem com lado maior até `cx`; o bool diz se há transparência. `orientation`: EXIF (1 a 8), aplicada depois de reduzir.
pub fn decode_wic(data: &[u8], cx: u32, orientation: u32) -> Res<(Dib, bool)> {
    if data.len() > u32::MAX as usize { return Err(unreadable()); }
    unsafe {
        let f = wic()?;
        let s = SHCreateMemStream(Some(data)).ok_or_else(unreadable)?;
        let frame = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 { return Err(unreadable()); }
        let swap = (5..=8).contains(&orientation);
        let (ow, oh) = if swap { fit_size(h, w, cx) } else { fit_size(w, h, cx) };
        let sc = f.CreateBitmapScaler()?;
        let (sw, sh) = if swap { (oh, ow) } else { (ow, oh) };
        sc.Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant)?;
        let mut src: IWICBitmapSource = sc.cast()?;
        if (2..=8).contains(&orientation) {
            let (r90, r180, r270, fh, fv) = (WICBitmapTransformRotate90, WICBitmapTransformRotate180, WICBitmapTransformRotate270, WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical);
            let o = [fh, r180, fv, WICBitmapTransformOptions(r90.0 | fh.0), r90, WICBitmapTransformOptions(r270.0 | fh.0), r270][orientation as usize - 2];
            if let Ok(r) = f.CreateBitmapFlipRotator() { if r.Initialize(&sc, o).is_ok() { src = r.cast()?; } }
        }
        let conv = f.CreateFormatConverter()?;
        conv.Initialize(&src, &PBGRA32, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut cw, mut ch) = (0, 0);
        conv.GetSize(&mut cw, &mut ch)?; // sem a rotação, o tamanho é o de antes dela
        let mut d = Dib::new(cw, ch).ok_or_else(unreadable)?;
        let stride = d.stride() as u32;
        conv.CopyPixels(std::ptr::null(), stride, d.pixels_mut())?;
        let alpha = d.pixels().chunks_exact(4).any(|p| p[3] != 255);
        Ok((d, alpha))
    }
}
/// Tamanho em pixels e DPI (0 = não informado).
pub fn wic_info(data: &[u8]) -> Res<(u32, u32, f64)> {
    unsafe {
        let s = SHCreateMemStream(Some(data)).ok_or_else(unreadable)?;
        let frame = wic()?.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        frame_info(&frame)
    }
}
pub fn frame_info(frame: &IWICBitmapFrameDecode) -> Res<(u32, u32, f64)> {
    let (mut w, mut h, mut dx, mut dy) = (0, 0, 0.0, 0.0);
    unsafe {
        frame.GetSize(&mut w, &mut h)?;
        let dpi = if frame.GetResolution(&mut dx, &mut dy).is_ok() && dx > 1.0 && dx != 96.0 { dx } else { 0.0 };
        Ok((w, h, dpi))
    }
}

/// HDC de memória com o bitmap selecionado; desfaz tudo sozinho.
pub struct MemDc { pub dc: HDC, old: HGDIOBJ }
impl MemDc {
    pub fn new(d: &Dib) -> Self { unsafe { let dc = CreateCompatibleDC(None); Self { dc, old: SelectObject(dc, d.handle().into()) } } }
}
impl Drop for MemDc { fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); let _ = DeleteDC(self.dc); } } }

/// Prévia WMF do cabeçalho binário de EPS (DOS EPS).
pub fn wmf(p: &[u8], cx: u32) -> Res<Dib> {
    let p = if p.len() > 22 && le(&p[..4]) == 0x9AC6CDD7 { &p[22..] } else { p }; // cabeçalho "placeable"
    windows::core::link!("gdi32.dll" "system" fn SetWinMetaFileBits(n: u32, data: *const u8, dc: HDC, mfp: *const core::ffi::c_void) -> HENHMETAFILE);
    unsafe {
        struct Emf(HENHMETAFILE);
        impl Drop for Emf { fn drop(&mut self) { unsafe { let _ = DeleteEnhMetaFile(Some(self.0)); } } }
        let e = SetWinMetaFileBits(p.len() as u32, p.as_ptr(), HDC::default(), std::ptr::null());
        if e.is_invalid() { return Err(unreadable()); }
        let e = Emf(e);
        let mut hdr = ENHMETAHEADER::default();
        GetEnhMetaFileHeader(e.0, size_of::<ENHMETAHEADER>() as u32, Some(&mut hdr));
        let b = hdr.rclBounds;
        let side = |a: i32, b: i32| b.saturating_sub(a).max(1) as u32;
        let (w, h) = (side(b.left, b.right), side(b.top, b.bottom));
        let (mut ow, mut oh) = fit_size(w, h, cx);
        if ow < cx / 2 && oh < cx / 2 { let k = cx as f64 / w.max(h) as f64; (ow, oh) = ((w as f64 * k) as u32, (h as f64 * k) as u32); }
        let mut d = Dib::new(ow, oh).ok_or_else(unreadable)?;
        d.pixels_mut().fill(255);
        let _ = PlayEnhMetaFile(MemDc::new(&d).dc, e.0, &RECT { left: 0, top: 0, right: ow as i32, bottom: oh as i32 });
        d.pixels_mut().chunks_exact_mut(4).for_each(|p| p[3] = 255);
        Ok(d)
    }
}

/// Prévia EPSI: bitmap em hexadecimal entre %%BeginPreview e %%EndPreview.
pub fn epsi(b: &[u8], cx: u32) -> Option<Dib> {
    let p = &b[find(b, b"%%BeginPreview:")? + 15..];
    let line = String::from_utf8_lossy(&p[..p.len().min(127)]).into_owned();
    let mut n = line.split_ascii_whitespace().map(super::atoi);
    let (w, h, depth) = (n.next()?, n.next()?, n.next()?);
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || !matches!(depth, 1 | 2 | 4 | 8) { return None; }
    let (w, h, depth) = (w as u32, h as u32, depth as usize);
    let p = &p[p.iter().position(|c| matches!(c, b'\n' | b'\r'))?..];
    let p = &p[..find(p, b"%%EndPreview").unwrap_or(p.len())];
    let row_bytes = (w as usize * depth).div_ceil(8);
    let hex: Vec<u8> = p.iter().filter_map(|c| (*c as char).to_digit(16).map(|v| v as u8)).collect();
    if hex.len() / 2 < row_bytes * h as usize { return None; }
    let (ow, oh) = fit_size(w, h, cx);
    let mut d = Dib::new(ow, oh)?;
    let maxv = (1u32 << depth) - 1;
    for (i, d) in d.pixels_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % ow, i as u32 / ow);
        let bit = (x * w / ow) as usize * depth;
        let at = (y * h / oh) as usize * row_bytes + bit / 8;
        let byte = (hex[at * 2] << 4 | hex[at * 2 + 1]) as u32;
        let g = ((byte >> (8 - depth - bit % 8) & maxv) * 255 / maxv) as u8;
        d.copy_from_slice(&[g, g, g, 255]);
    }
    Some(d)
}

// ---------- SVG ----------
pub fn looks_like_svg(b: &[u8]) -> bool { find(&b[..b.len().min(64 << 10)], b"<svg").is_some() }

/// Tamanho declarado no <svg> (viewBox ou width/height), para manter a proporção.
pub fn svg_size(b: &[u8]) -> Option<(f32, f32)> {
    let p = &b[find(b, b"<svg")?..];
    let tag = String::from_utf8_lossy(&p[..p.iter().position(|c| *c == b'>')?]).into_owned();
    let attr = |name: &str| -> String {
        for (k, _) in tag.match_indices(name) {
            if !tag[..k].ends_with(|c: char| c.is_ascii_whitespace() || c == '\x0B') { continue; }
            let Some(q) = tag[k..].find(['"', '\'']).map(|q| k + q) else { continue };
            if !tag[k..q].contains('=') { continue; }
            let quote = tag.as_bytes()[q] as char;
            return tag[q + 1..].split_once(quote).map(|v| v.0.to_string()).unwrap_or_default();
        }
        String::new()
    };
    if let [_, _, w, h] = scan_floats(&attr("viewBox").replace(',', " "), 4)[..] { if w > 0.0 && h > 0.0 { return Some((w as f32, h as f32)); } }
    let (w, h) = (attr("width"), attr("height"));
    if w.contains('%') || h.contains('%') { return None; }
    match (scan_floats(&w, 1)[..].first(), scan_floats(&h, 1)[..].first()) { (Some(w), Some(h)) if *w > 0.0 && *h > 0.0 => Some((*w as f32, *h as f32)), _ => None }
}

pub fn svg(b: &[u8], cx: u32) -> Res<Dib> {
    let (sw, sh) = svg_size(b).unwrap_or((1.0, 1.0));
    let side = |v: f32| (v as u32).max(1);
    let (w, h) = if sw >= sh { (cx, side(cx as f32 * sh / sw)) } else { (side(cx as f32 * sw / sh), cx) };
    unsafe {
        let bmp = wic()?.CreateBitmap(w, h, &PBGRA32, WICBitmapCacheOnLoad)?;
        let dc: ID2D1DeviceContext5 = d2d()?.CreateWicBitmapRenderTarget(&bmp, &target_props(D2D1_RENDER_TARGET_TYPE_SOFTWARE))?.cast()?;
        let s = SHCreateMemStream(Some(b)).ok_or_else(unreadable)?;
        let doc = dc.CreateSvgDocument(&s, D2D_SIZE_F { width: w as f32, height: h as f32 })?;
        if let Ok(root) = doc.GetRoot() {
            // Sem viewBox, cria um a partir de width/height para escalar ao tamanho pedido.
            if !root.IsAttributeSpecified(w!("viewBox"), None).as_bool() {
                let get = |n| { let mut v = 0f32; let _ = root.GetAttributeValue2(n, D2D1_SVG_ATTRIBUTE_POD_TYPE_FLOAT, &mut v as *mut f32 as _, 4); v };
                let vb = D2D1_SVG_VIEWBOX { x: 0.0, y: 0.0, width: get(w!("width")), height: get(w!("height")) };
                if vb.width > 0.0 && vb.height > 0.0 { let _ = root.SetAttributeValue2(w!("viewBox"), D2D1_SVG_ATTRIBUTE_POD_TYPE_VIEWBOX, &vb as *const _ as _, size_of_val(&vb) as u32); }
            }
            for n in [w!("width"), w!("height")] { let _ = root.SetAttributeValue3(n, D2D1_SVG_ATTRIBUTE_STRING_TYPE_SVG, w!("100%")); }
        }
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F::default()));
        dc.DrawSvgDocument(&doc);
        dc.EndDraw(None, None)?;
        let mut d = Dib::new(w, h).ok_or_else(unreadable)?;
        let stride = d.stride() as u32;
        bmp.CopyPixels(std::ptr::null(), stride, d.pixels_mut())?;
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tamanho_do_svg() {
        for (s, want) in [
            ("<svg viewBox='0,0,20 10' width=\"5\">", Some((20.0, 10.0))), ("<svg width=\"12.5px\" height = '4mm'>", Some((12.5, 4.0))),
            ("<svg width=\"100%\" height=\"4\">", None), ("<svg stroke-width=\"3\" height=\"4\">", None), ("<svg viewBox=\"0 0 0 9\" width='1' height='2'>", Some((1.0, 2.0))),
            ("<svg width=\"1", None), ("<svg width=\"1 height=2>", None),
        ] { assert_eq!(svg_size(s.as_bytes()), want, "{s}"); }
    }
    #[test]
    fn previa_epsi() {
        let e = b"%!PS\n%%BeginPreview: 2 2 1 2\n% 80\n% 40\n%%EndPreview\n";
        let d = epsi(e, 256).unwrap();
        assert_eq!((d.w, d.ht, d.pixels()[0], d.pixels()[4], d.pixels()[8], d.pixels()[12]), (2, 2, 255, 0, 0, 255));
        for n in 0..e.len() { epsi(&e[..n], 256); }
        assert!(epsi(b"%%BeginPreview: 9000 2 1 2\n00", 256).is_none());
    }
}

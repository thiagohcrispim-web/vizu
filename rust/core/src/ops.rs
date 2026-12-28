//! Ferramentas de imagem (recortar, girar, espelhar, redimensionar, tons de cinza, fundo) e gravação em PNG, JPG, WEBP,
//! TIFF (várias páginas), BMP, GIF e ICO.
use crate::{canvas::{wic, PBGRA32}, dib::Dib, error::{Error, Res}, formats::{read_at, stream_size}, i18n::t, text::hp, webp};
use std::{fs, io::Write, path::Path};
use windows::{core::{Interface, GUID, HSTRING, PWSTR}, Win32::{Foundation::GENERIC_WRITE, Graphics::Imaging::*, System::{Com::{IStream, StructuredStorage::{IPropertyBag2, PROPBAG2}}, Variant::VARIANT}, UI::Shell::SHCreateMemStream}};

/// A ordem é a do C++ (o menu circular guarda o número).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Format { #[default] Png, Jpg, Pdf, Webp, Tiff, Bmp, Gif, Ico, Svg, Eps }
impl Format {
    pub const ALL: [Self; 10] = [Self::Png, Self::Jpg, Self::Pdf, Self::Webp, Self::Tiff, Self::Bmp, Self::Gif, Self::Ico, Self::Svg, Self::Eps];
    pub fn ext(self) -> &'static str { [".png", ".jpg", ".pdf", ".webp", ".tif", ".bmp", ".gif", ".ico", ".svg", ".eps"][self as usize] }
    pub fn name(self) -> &'static str { ["PNG", "JPG", "PDF", "WEBP", "TIFF", "BMP", "GIF", "ICO", "SVG", "EPS"][self as usize] }
    pub fn has_alpha(self) -> bool { matches!(self, Self::Png | Self::Webp | Self::Tiff | Self::Ico | Self::Gif | Self::Svg) }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    /// Cabe dentro (0 = sem limite); a escala é aplicada antes.
    pub max_w: u32, pub max_h: u32, pub scale_pct: u32,
    /// 0, 90, 180 ou 270 (horário).
    pub rotate: u32,
    pub flip_h: bool, pub flip_v: bool, pub gray: bool,
    /// Fundo 0xRRGGBB da transparência. None = manter (branco se o formato não tem alfa).
    pub bg: Option<u32>,
    /// Recorte normalizado (0..1): x0, y0, x1, y1.
    pub crop: Option<[f32; 4]>,
}
impl Default for Edit {
    fn default() -> Self { Self { max_w: 0, max_h: 0, scale_pct: 100, rotate: 0, flip_h: false, flip_v: false, gray: false, bg: None, crop: None } }
}
impl Edit { pub fn any(&self) -> bool { *self != Self::default() } }

fn no_memory() -> Error { Error::msg(t("sem memória para a imagem", "not enough memory for the image", "sin memoria para la imagen")) }

/// Aplica as edições e devolve um bitmap novo. `opaque`: fundo branco se nenhum foi escolhido.
pub fn apply(src: &Dib, e: &Edit, opaque: bool) -> Res<Dib> {
    let (w, h) = (src.w, src.ht);
    let f = wic()?;
    let swap = matches!(e.rotate, 90 | 270);
    let mut d = unsafe {
        let mut cur: IWICBitmapSource = f.CreateBitmapFromMemory(w, h, &PBGRA32, src.stride() as u32, src.pixels())?.cast()?;
        let (mut cw, mut ch) = (w, h);
        if let Some([x0, y0, x1, y1]) = e.crop {
            let part = |a: f32, b: f32, n: u32| { let at = ((a.min(b) * n as f32) as i32).clamp(0, n as i32 - 1); (at, (((b - a).abs() * n as f32) as i32).max(1).min(n as i32 - at)) };
            let ((x, rw), (y, rh)) = (part(x0, x1, w), part(y0, y1, h));
            let clip = f.CreateBitmapClipper()?;
            clip.Initialize(&cur, &WICRect { X: x, Y: y, Width: rw, Height: rh })?;
            (cur, cw, ch) = (clip.cast()?, rw as u32, rh as u32);
        }
        // Tamanho: a escala e depois o limite, medidos já girados (giro e espelho são feitos à mão, no fim)
        let (tw, th) = if swap { (ch, cw) } else { (cw, ch) };
        let mut k = e.scale_pct as f64 / 100.0;
        if e.max_w > 0 && tw as f64 * k > e.max_w as f64 { k = e.max_w as f64 / tw as f64; }
        if e.max_h > 0 && th as f64 * k > e.max_h as f64 { k = k.min(e.max_h as f64 / th as f64); }
        let side = |n: u32| ((n as f64 * k + 0.5) as u32).max(1);
        let (mut nw, mut nh) = (side(cw), side(ch));
        if (nw, nh) != (cw, ch) {
            let sc = f.CreateBitmapScaler()?;
            if sc.Initialize(&cur, nw, nh, WICBitmapInterpolationModeHighQualityCubic).is_ok() { cur = sc.cast()?; } else { (nw, nh) = (cw, ch); }
        }
        let mut d = Dib::new(nw, nh).ok_or_else(no_memory)?;
        let stride = d.stride() as u32;
        cur.CopyPixels(std::ptr::null(), stride, d.pixels_mut())?;
        d
    };
    if e.rotate != 0 || e.flip_h || e.flip_v {
        let (nw, nh) = (d.w as usize, d.ht as usize);
        let (rw, rh) = if swap { (nh, nw) } else { (nw, nh) };
        let mut r = Dib::new(rw as u32, rh as u32).ok_or_else(no_memory)?;
        let s = d.pixels();
        for (i, p) in r.pixels_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % rw, i / rw);
            let (dx, dy) = (if e.flip_h { rw - 1 - x } else { x }, if e.flip_v { rh - 1 - y } else { y }); // espelho no resultado
            let (sx, sy) = match e.rotate { 90 => (dy, nh - 1 - dx), 180 => (nw - 1 - dx, nh - 1 - dy), 270 => (nw - 1 - dy, dx), _ => (dx, dy) };
            p.copy_from_slice(&s[(sy * nw + sx) * 4..][..4]);
        }
        d = r;
    }
    let bg = e.bg.or(opaque.then_some(0xFFFFFF)).map(|c| [c & 255, c >> 8 & 255, c >> 16 & 255]);
    for p in d.pixels_mut().chunks_exact_mut(4) {
        if let Some(bg) = bg {
            let a = 255 - p[3] as u32;
            for k in 0..3 { p[k] = p[k].wrapping_add((bg[k] * a / 255) as u8); }
            p[3] = 255;
        }
        if e.gray { let y = (p[2] as u32 * 54 + p[1] as u32 * 183 + p[0] as u32 * 19) >> 8; p[..3].fill(y as u8); } // luminância (Rec. 709)
    }
    Ok(d)
}

/// Pixels sem pré-multiplicação, em RGBA ou BGRA, para os gravadores que não a aceitam.
pub fn straight(px: &[u8], rgba: bool) -> Vec<u8> {
    let mut v = px.to_vec();
    for p in v.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] { *c = if a > 0 { (*c as u32 * 255 / a).min(255) as u8 } else { 0 }; }
        if rgba { p.swap(0, 2); }
    }
    v
}
/// BGR de 24 bits sobre branco, com linhas alinhadas em 4 bytes; o segundo valor é o tamanho da linha.
fn bgr_on_white(d: &Dib) -> (Vec<u8>, u32) {
    let stride = (d.w as usize * 3).next_multiple_of(4);
    let mut v = vec![0u8; stride * d.ht as usize];
    for (s, o) in d.pixels().chunks_exact(d.stride()).zip(v.chunks_exact_mut(stride)) {
        for (s, o) in s.chunks_exact(4).zip(o.chunks_exact_mut(3)) { for k in 0..3 { o[k] = s[k].wrapping_add(255 - s[3]); } }
    }
    (v, stride as u32)
}
fn set_option(props: &Option<IPropertyBag2>, name: &str, v: VARIANT) {
    let n = HSTRING::from(name);
    if let Some(p) = props { unsafe { let _ = p.Write(1, &PROPBAG2 { pstrName: PWSTR(n.as_ptr() as _), ..Default::default() }, &v); } } // opção que o gravador não conhece: segue com o padrão
}
/// Uma ou mais imagens pelo WIC (só o TIFF aceita várias; o GIF vira 256 cores).
fn encode_wic(frames: &[&Dib], out: &IStream, f: Format, quality: f32, dpi: f64) -> Res<()> {
    let container: GUID = match f { Format::Jpg => GUID_ContainerFormatJpeg, Format::Tiff => GUID_ContainerFormatTiff, Format::Bmp => GUID_ContainerFormatBmp, Format::Gif => GUID_ContainerFormatGif, _ => GUID_ContainerFormatPng };
    unsafe {
        let w = wic()?;
        let enc = w.CreateEncoder(&container, std::ptr::null())?;
        enc.Initialize(out, WICBitmapEncoderNoCache)?;
        for d in frames {
            let (buf, stride, pf) = if matches!(f, Format::Jpg | Format::Bmp) { let (b, s) = bgr_on_white(d); (b, s, GUID_WICPixelFormat24bppBGR) } else { (straight(d.pixels(), false), d.stride() as u32, GUID_WICPixelFormat32bppBGRA) };
            let bmp = w.CreateBitmapFromMemory(d.w, d.ht, &pf, stride, &buf)?;
            let (mut fr, mut props) = (None, None);
            enc.CreateNewFrame(&mut fr, &mut props)?;
            let fr: IWICBitmapFrameEncode = fr.ok_or_else(no_memory)?;
            if f == Format::Jpg { set_option(&props, "ImageQuality", VARIANT::from(quality)); }
            if f == Format::Tiff { set_option(&props, "TiffCompressionMethod", VARIANT::from(WICTiffCompressionZIP.0 as u8)); }
            fr.Initialize(props.as_ref())?;
            if dpi > 0.0 { let _ = fr.SetResolution(dpi, dpi); }
            let mut src: IWICBitmapSource = bmp.cast()?;
            if f == Format::Gif {
                let indexed = || -> windows::core::Result<_> {
                    let pal = w.CreatePalette()?;
                    pal.InitializeFromBitmap(&bmp, 256, true)?;
                    let c = w.CreateFormatConverter()?;
                    c.Initialize(&bmp, &GUID_WICPixelFormat8bppIndexed, WICBitmapDitherTypeErrorDiffusion, &pal, 0.0, WICBitmapPaletteTypeCustom)?;
                    Ok((pal, c.cast()?))
                };
                if let Ok((pal, c)) = indexed() { let _ = fr.SetPalette(&pal); src = c; }
            }
            fr.WriteSource(&src, std::ptr::null())?;
            fr.Commit()?;
        }
        enc.Commit()?;
        Ok(())
    }
}
/// Uma imagem codificada na memória (PNG, JPG, BMP, GIF ou TIFF).
pub fn encoded(d: &Dib, f: Format, quality: f32, dpi: f64) -> Res<Vec<u8>> {
    let s = unsafe { SHCreateMemStream(None) }.ok_or_else(no_memory)?;
    encode_wic(&[d], &s, f, quality, dpi)?;
    read_at(&s, 0, stream_size(&s)).filter(|b| !b.is_empty()).ok_or_else(no_memory)
}

/// ICO com vários tamanhos (16 a 256), cada um com a imagem centralizada num quadrado transparente.
fn ico(d: &Dib) -> Res<Vec<u8>> {
    const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    let mut pngs = vec![];
    for s in SIZES {
        let mut e = Edit { max_w: s, max_h: s, ..Default::default() };
        if d.w < s && d.ht < s { e.scale_pct = 100 * s / d.w.max(d.ht); } // amplia ícones pequenos
        let fit = apply(d, &e, false)?;
        let mut sq = Dib::new(s, s).ok_or_else(no_memory)?;
        let (fw, fh) = (fit.w.min(s) as usize, fit.ht.min(s) as usize);
        let (ox, oy) = ((s as usize - fw) / 2, (s as usize - fh) / 2);
        let stride = sq.stride();
        for (src, dst) in fit.pixels().chunks_exact(fit.stride()).zip(sq.pixels_mut().chunks_exact_mut(stride).skip(oy)) { dst[ox * 4..][..fw * 4].copy_from_slice(&src[..fw * 4]); }
        pngs.push(encoded(&sq, Format::Png, 1.0, 0.0)?);
    }
    let mut o = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut at = 6 + 16 * SIZES.len();
    for (s, p) in SIZES.iter().zip(&pngs) {
        let s = *s as u8; // 256 vira 0, como manda o formato
        o.extend([s, s, 0, 0, 1, 0, 32, 0]);
        o.extend((p.len() as u32).to_le_bytes());
        o.extend((at as u32).to_le_bytes());
        at += p.len();
    }
    pngs.iter().for_each(|p| o.extend(p));
    Ok(o)
}

/// Cria o arquivo (nunca sobrescreve). Vários quadros só em TIFF. `dpi` 0 = não grava.
pub fn save(frames: &[&Dib], path: &Path, f: Format, quality: f32, dpi: f64) -> Res<()> {
    let first = *frames.first().ok_or_else(|| Error::msg(t("nada para gravar", "nothing to save", "nada para guardar")))?;
    match f {
        Format::Webp => write_new(path, &webp::encode(first, quality)?),
        Format::Ico => write_new(path, &ico(first)?),
        // SVG e EPS saem do documento original (vector_convert, cdr); PDF sai do PdfWriter: imagem disfarçada de vetor, nunca.
        Format::Svg | Format::Eps | Format::Pdf => Err(Error::msg(t("este formato precisa do documento original", "this format needs the original document", "este formato necesita el documento original"))),
        _ => {
            fs::File::create_new(path)?; // reserva o nome; o WIC grava por cima deste
            let write = || {
                let s = unsafe { wic()?.CreateStream()? };
                unsafe { s.InitializeFromFilename(&hp(path), GENERIC_WRITE.0)?; }
                encode_wic(if f == Format::Tiff { frames } else { &frames[..1] }, &s.cast()?, f, quality, dpi)
            };
            write().inspect_err(|_| { let _ = fs::remove_file(path); })
        }
    }
}

/// `WriteFileBytes`: cria, nunca sobrescreve, e apaga o que ficou pela metade.
pub fn write_new(path: &Path, data: &[u8]) -> Res<()> {
    let mut f = fs::File::create_new(path)?;
    f.write_all(data).map_err(|e| { let _ = fs::remove_file(path); Error::from(e) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formats::raster::decode_wic, text::{temp_dir, unique_path}, win::Com};
    /// 3 x 2 com cada pixel de uma cor: (x*80, y*100, 7), opaco.
    fn sample() -> Dib {
        let mut d = Dib::new(3, 2).unwrap();
        d.pixels_mut().chunks_exact_mut(4).enumerate().for_each(|(i, p)| p.copy_from_slice(&[7, (i / 3 * 100) as u8, (i % 3 * 80) as u8, 255]));
        d
    }
    /// (x, y) de origem de cada pixel.
    fn origin(d: &Dib) -> Vec<(u8, u8)> { d.pixels().chunks_exact(4).map(|p| (p[2] / 80, p[1] / 100)).collect() }
    #[test]
    fn gira_espelha_recorta() {
        let _c = Com::sta();
        let s = sample();
        let go = |e: Edit| { let d = apply(&s, &e, false).unwrap(); ((d.w, d.ht), origin(&d)) };
        let e = Edit::default();
        assert_eq!(go(Edit { rotate: 90, ..e.clone() }), ((2, 3), vec![(0, 1), (0, 0), (1, 1), (1, 0), (2, 1), (2, 0)]));
        assert_eq!(go(Edit { rotate: 180, ..e.clone() }), ((3, 2), vec![(2, 1), (1, 1), (0, 1), (2, 0), (1, 0), (0, 0)]));
        assert_eq!(go(Edit { rotate: 270, ..e.clone() }), ((2, 3), vec![(2, 0), (2, 1), (1, 0), (1, 1), (0, 0), (0, 1)]));
        assert_eq!(go(Edit { flip_h: true, ..e.clone() }).1[..3], [(2, 0), (1, 0), (0, 0)]);
        assert_eq!(go(Edit { flip_v: true, ..e.clone() }).1[..3], [(0, 1), (1, 1), (2, 1)]);
        assert_eq!(go(Edit { crop: Some([1.0, 1.0, 0.34, 0.5]), ..e.clone() }), ((1, 1), vec![(1, 1)]));
        assert_eq!(go(Edit { crop: Some([1.0, 1.0, 1.0, 1.0]), ..e.clone() }), ((1, 1), vec![(2, 1)])); // vazio: sobra um pixel
        assert_eq!(go(Edit { max_w: 1, rotate: 90, ..e.clone() }).0, (1, 2));
        assert_eq!(go(Edit { scale_pct: 200, max_h: 3, ..e }).0, (5, 3));
    }
    #[test]
    fn fundo_e_cinza() {
        let _c = Com::sta();
        let mut s = Dib::new(1, 1).unwrap();
        s.pixels_mut().copy_from_slice(&[0, 0, 100, 128]);
        let px = |e: Edit, o| apply(&s, &e, o).unwrap().pixels().to_vec();
        assert_eq!(px(Edit::default(), false), [0, 0, 100, 128]);
        assert_eq!(px(Edit::default(), true), [127, 127, 227, 255]);
        assert_eq!(px(Edit { bg: Some(0x0000FF), ..Default::default() }, true), [127, 0, 100, 255]);
        assert_eq!(px(Edit { gray: true, ..Default::default() }, false), [21, 21, 21, 128]);
        assert_eq!(straight(s.pixels(), true), [199, 0, 0, 128]);
    }
    #[test]
    fn grava_e_le_de_volta() {
        let _c = Com::sta();
        let dir = temp_dir().join(format!("vizu-ops-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut s = apply(&sample(), &Edit { scale_pct: 1000, ..Default::default() }, false).unwrap();
        s.pixels_mut()[..4].fill(0);
        for f in [Format::Png, Format::Jpg, Format::Tiff, Format::Bmp, Format::Gif, Format::Ico, Format::Webp] {
            let p = unique_path(&dir, "a", f.ext());
            save(&[&s, &s], &p, f, 0.9, 300.0).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            let b = fs::read(&p).unwrap();
            if f != Format::Webp { // o wine não lê WEBP
                let (d, alpha) = decode_wic(&b, 4000, 1).unwrap_or_else(|e| panic!("{f:?}: {e}"));
                if f != Format::Ico { assert_eq!((d.w, d.ht), (30, 20), "{f:?}"); }
                if matches!(f, Format::Png | Format::Tiff) { assert!(alpha && d.pixels() == s.pixels(), "{f:?}"); }
            }
            assert!(save(&[&s], &p, f, 0.9, 0.0).is_err() && fs::read(&p).unwrap() == b, "{f:?} sobrescreveu");
        }
        let ico = fs::read(dir.join("a.ico")).unwrap();
        assert_eq!((&ico[..8], ico[6 + 16 * 6]), (&[0, 0, 1, 0, 7, 0, 16, 16][..], 0));
        assert!(save(&[&s], &dir.join("b.svg"), Format::Svg, 1.0, 0.0).is_err() && save(&[], &dir.join("b.png"), Format::Png, 1.0, 0.0).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 7);
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn formatos_e_edicao() {
        assert_eq!(Format::ALL.map(|f| f as u8), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert!(Format::Gif.has_alpha() && !Format::Jpg.has_alpha() && !Format::Eps.has_alpha());
        assert!(!Edit::default().any() && Edit { bg: Some(0), ..Default::default() }.any());
    }
}

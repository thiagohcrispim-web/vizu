//! Gravação de WEBP pela libwebp (FFI, ligada pelo build.rs), otimizada para o menor arquivo, como os compressores online:
//! método 6 (mais lento, menor), filtro automático e YUV "sharp". Fonte: a parte de WEBP do Ops.h.
use crate::{dib::Dib, error::{Error, Res}, i18n::t, ops::straight};
use std::{collections::HashSet, ffi::{c_int, c_void}};

// third_party/libwebp/src/webp/encode.h, versão 0x020F da ABI. O init recusa outra versão, então o layout não sai do lugar calado.
const ABI: c_int = 0x020F;
const MAX_SIDE: u32 = 16383;
#[repr(C)]
struct Config {
    lossless: c_int, quality: f32, method: c_int, image_hint: c_int, target_size: c_int, target_psnr: f32, segments: c_int, sns_strength: c_int,
    filter_strength: c_int, filter_sharpness: c_int, filter_type: c_int, autofilter: c_int, alpha_compression: c_int, alpha_filtering: c_int,
    alpha_quality: c_int, pass: c_int, show_compressed: c_int, preprocessing: c_int, partitions: c_int, partition_limit: c_int,
    emulate_jpeg_size: c_int, thread_level: c_int, low_memory: c_int, near_lossless: c_int, exact: c_int, use_delta_palette: c_int,
    use_sharp_yuv: c_int, qmin: c_int, qmax: c_int,
}
#[repr(C)]
struct Picture {
    use_argb: c_int, colorspace: c_int, width: c_int, height: c_int, yuv: [*mut u8; 3], y_stride: c_int, uv_stride: c_int, a: *mut u8, a_stride: c_int, pad1: [u32; 2],
    argb: *mut u32, argb_stride: c_int, pad2: [u32; 3],
    writer: Option<unsafe extern "C" fn(*const u8, usize, *const Picture) -> c_int>, custom_ptr: *mut c_void, extra_info_type: c_int, extra_info: *mut u8,
    stats: *mut c_void, error_code: c_int, progress_hook: *mut c_void, user_data: *mut c_void, pad3: [u32; 3], pad45: [*mut u8; 2], pad6: [u32; 8],
    memory: *mut c_void, memory_argb: *mut c_void, pad7: [*mut c_void; 2],
}
extern "C" {
    fn WebPGetEncoderVersion() -> c_int;
    fn WebPConfigInitInternal(c: *mut Config, preset: c_int, quality: f32, abi: c_int) -> c_int;
    fn WebPConfigLosslessPreset(c: *mut Config, level: c_int) -> c_int;
    fn WebPValidateConfig(c: *const Config) -> c_int;
    fn WebPPictureInitInternal(p: *mut Picture, abi: c_int) -> c_int;
    fn WebPPictureImportRGBA(p: *mut Picture, rgba: *const u8, stride: c_int) -> c_int;
    fn WebPPictureFree(p: *mut Picture);
    fn WebPEncode(c: *const Config, p: *mut Picture) -> c_int;
}
pub fn version() -> i32 { unsafe { WebPGetEncoderVersion() } }

unsafe extern "C" fn write(data: *const u8, n: usize, p: *const Picture) -> c_int {
    let out = &mut *((*p).custom_ptr as *mut Vec<u8>);
    if out.try_reserve(n).is_err() { return 0; }
    if n > 0 { out.extend_from_slice(std::slice::from_raw_parts(data, n)); }
    1
}
fn encode_rgba(rgba: &[u8], w: u32, h: u32, lossless: bool, quality: f32) -> Option<Vec<u8>> {
    const PHOTO: c_int = 2;
    assert!(rgba.len() == w as usize * h as usize * 4);
    unsafe {
        let mut c: Config = std::mem::zeroed();
        if lossless {
            if WebPConfigInitInternal(&mut c, 0, 75.0, ABI) == 0 || WebPConfigLosslessPreset(&mut c, if w * h > 4_000_000 { 4 } else { 6 }) == 0 { return None; }
        } else {
            if WebPConfigInitInternal(&mut c, PHOTO, quality * 100.0, ABI) == 0 { return None; }
            (c.method, c.autofilter, c.use_sharp_yuv, c.alpha_quality) = (6, 1, 1, 85);
        }
        c.thread_level = 1;
        if WebPValidateConfig(&c) == 0 { return None; }
        let mut p: Picture = std::mem::zeroed();
        if WebPPictureInitInternal(&mut p, ABI) == 0 { return None; }
        let mut out: Vec<u8> = vec![];
        (p.width, p.height, p.use_argb) = (w as c_int, h as c_int, lossless as c_int);
        p.writer = Some(write);
        p.custom_ptr = &mut out as *mut Vec<u8> as _;
        let ok = WebPPictureImportRGBA(&mut p, rgba.as_ptr(), w as c_int * 4) != 0 && WebPEncode(&c, &mut p) != 0;
        WebPPictureFree(&mut p);
        (ok && !out.is_empty()).then_some(out)
    }
}

/// `quality` de 0 a 1; a partir de 0,995 é sempre sem perdas. Em gráficos (poucas cores: logos, ícones, prints) também
/// tenta sem perdas, que costuma ser menor e mais nítido, e fica com o menor.
pub fn encode(d: &Dib, quality: f32) -> Res<Vec<u8>> {
    if d.w > MAX_SIDE || d.ht > MAX_SIDE {
        return Err(Error::msg(t("o WEBP só aceita imagens de até 16383 px de lado", "WEBP only accepts images up to 16383 px per side", "WEBP solo acepta imágenes de hasta 16383 px por lado")));
    }
    let rgba = straight(d.pixels(), true);
    let forced = quality >= 0.995;
    let n = rgba.len() / 4;
    let graphic = !forced && n <= 16_000_000 && {
        let mut seen = HashSet::new();
        rgba.chunks_exact(4).step_by(1 + n / 400_000).all(|c| { seen.insert([c[0], c[1], c[2], c[3]]); seen.len() <= 1024 })
    };
    let first = encode_rgba(&rgba, d.w, d.ht, forced, quality.clamp(0.0, 1.0))
        .ok_or_else(|| Error::msg(t("não foi possível gerar o WEBP", "could not create the WEBP", "no se pudo crear el WEBP")))?;
    let alt = if graphic { encode_rgba(&rgba, d.w, d.ht, true, quality) } else { None };
    Ok(match alt { Some(a) if a.len() < first.len() => a, _ => first })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn biblioteca_ligada() { assert!(version() >> 16 >= 1); }
    #[test]
    fn escolhe_o_menor() {
        let kind = |b: &[u8]| { assert!(b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" && b.len() as u32 == u32::from_le_bytes(b[4..8].try_into().unwrap()) + 8); String::from_utf8_lossy(&b[12..16]).into_owned() };
        let mut d = Dib::new(64, 64).unwrap();
        d.pixels_mut().chunks_exact_mut(4).enumerate().for_each(|(i, p)| p.copy_from_slice(if i % 64 < 32 { &[0, 0, 255, 255] } else { &[0, 0, 0, 0] }));
        assert_eq!(kind(&encode(&d, 0.75).unwrap()), "VP8L"); // duas cores: sem perdas
        let mut s = 1u32;
        d.pixels_mut().chunks_exact_mut(4).enumerate().for_each(|(i, p)| { s = s.wrapping_mul(1103515245).wrapping_add(12345); let n = (s >> 24) as u8 / 8; p.copy_from_slice(&[(i / 64 * 3) as u8 + n, (i % 64 * 3) as u8 + n, 90 + n, 255]); });
        assert_eq!(kind(&encode(&d, 0.75).unwrap()), "VP8 ");
        assert_eq!(kind(&encode(&d, 1.0).unwrap()), "VP8L");
        assert!(encode(&Dib::new(16384, 1).unwrap(), 0.75).is_err());
    }
}

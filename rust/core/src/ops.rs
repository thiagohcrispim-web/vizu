//! Ferramentas de imagem e gravação em PNG, JPG, WEBP, TIFF, BMP, GIF e ICO. Fonte: Ops.h. Dono: A (tipos e write_new já portados).
use crate::{dib::Dib, error::{Error, Res}, not_ported};
use std::{fs, io::Write, path::Path};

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

pub fn apply(_src: &Dib, _e: &Edit, _opaque: bool) -> Res<Dib> { Err(not_ported!("ops::apply")) }
/// Cria o arquivo (nunca sobrescreve). Vários quadros só em TIFF. `dpi` 0 = não grava.
pub fn save(_frames: &[&Dib], _path: &Path, _f: Format, _quality: f32, _dpi: f64) -> Res<()> { Err(not_ported!("ops::save")) }

/// `WriteFileBytes`: cria, nunca sobrescreve, e apaga o que ficou pela metade.
pub fn write_new(path: &Path, data: &[u8]) -> Res<()> {
    let mut f = fs::File::create_new(path)?;
    f.write_all(data).map_err(|e| { let _ = fs::remove_file(path); Error::from(e) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formatos_e_edicao() {
        assert_eq!(Format::ALL.map(|f| f as u8), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert!(Format::Gif.has_alpha() && !Format::Jpg.has_alpha() && !Format::Eps.has_alpha());
        assert!(!Edit::default().any() && Edit { bg: Some(0), ..Default::default() }.any());
    }
}

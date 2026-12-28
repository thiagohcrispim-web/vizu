//! Decodificadores (PSD, AI, INDD, SVG, RAW, Affinity, paletas...). Fonte: Formats.h. Dono: A.
use crate::{dib::Dib, error::Res, not_ported, palette_font::Swatch};
use windows::Win32::System::Com::IStream;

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

/// Imagem com lado maior até `cx`. `page` começa em 0; `hq` = prévia e conversão (a miniatura usa false).
pub fn render(_s: &IStream, _ext: &str, _cx: u32, _page: u32, _hq: bool) -> Res<Rendered> { Err(not_ported!("formats::render")) }
pub fn get_info(_s: &IStream, _ext: &str) -> Res<Info> { Err(not_ported!("formats::get_info")) }
pub fn read_psd_header(_s: &IStream) -> Res<PsdHeader> { Err(not_ported!("formats::read_psd_header")) }
pub fn psd_has_real_composite(_s: &IStream) -> Res<bool> { Err(not_ported!("formats::psd_has_real_composite")) }
pub fn psd_layers(_s: &IStream, _cx: u32) -> Res<Dib> { Err(not_ported!("formats::psd_layers")) }
pub fn read_palette(_s: &IStream, _ext: &str) -> Res<Vec<Swatch>> { Err(not_ported!("formats::read_palette")) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listas() {
        assert!(is_raw(".CR2") && !is_raw(".aco") && is_palette_ext(".ase") && handles(".pdf") && !has_thumbnail(".pdf") && is_font_ext(".TTF") && !is_font_ext(".pdf"));
        assert_eq!(EXTENSIONS.len() - RAW_FROM, 21);
    }
}

//! Camadas do PSD, paletas (HEX/CSS, ASE e ACO). Fonte: Extras.h. Dono: A (safe_name já portado).
use crate::{dib::Dib, error::Res, not_ported, palette_font::Swatch};
use windows::Win32::System::Com::IStream;

#[derive(Debug)]
pub struct Layer { pub name: String, pub top: i32, pub left: i32, pub bottom: i32, pub right: i32, pub hidden: bool, pub dib: Dib }

/// A primeira é a de baixo no Photoshop.
pub fn psd_layers(_s: &IStream) -> Res<Vec<Layer>> { Err(not_ported!("extras::psd_layers")) }
pub fn write_aco(_sw: &[Swatch]) -> Res<Vec<u8>> { Err(not_ported!("extras::write_aco")) }
pub fn write_ase(_sw: &[Swatch]) -> Res<Vec<u8>> { Err(not_ported!("extras::write_ase")) }
pub fn palette_text(_sw: &[Swatch], _title: &str) -> Res<String> { Err(not_ported!("extras::palette_text")) }
pub fn safe_name(n: &str) -> String {
    let s: String = n.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    match s.trim_end_matches([' ', '.']) { "" => "sem nome".into(), t => t.into() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nomes() { assert_eq!(["a/b:c. ", " ..", "ok"].map(super::safe_name), ["a_b_c", "sem nome", "ok"]); }
}

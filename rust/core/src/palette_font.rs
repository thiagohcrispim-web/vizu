//! Folhas de amostra de paletas e fontes. Fonte: PaletteFont.h. Dono: A.
use crate::{dib::Dib, error::Res, not_ported};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swatch { pub name: String, pub r: u8, pub g: u8, pub b: u8 }

pub fn render_palette(_sw: &[Swatch], _cx: u32) -> Res<Dib> { Err(not_ported!("palette_font::render_palette")) }
pub fn render_font(_data: &[u8], _cx: u32) -> Res<Dib> { Err(not_ported!("palette_font::render_font")) }

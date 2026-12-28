//! OCR do Windows. Fonte: Ocr.h. Dono: A.
use crate::{error::Res, not_ported};

#[derive(Debug, Clone, PartialEq)]
pub struct LineBox { pub text: String, pub x0: f32, pub y0: f32, pub x1: f32, pub y1: f32 }
#[derive(Debug, Clone, Default)]
pub struct Read { pub text: String, pub lang: String, pub lines: Vec<LineBox> }

/// Idiomas de OCR instalados.
pub fn languages() -> Res<Vec<String>> { Err(not_ported!("ocr::languages")) }
/// BGRA de cima para baixo. `keep_lines`: mantém as quebras de linha. Rode fora da thread da janela.
pub fn recognize(_bgra: &[u8], _w: u32, _h: u32, _stride: usize, _keep_lines: bool) -> Res<Read> { Err(not_ported!("ocr::recognize")) }

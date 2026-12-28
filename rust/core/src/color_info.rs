//! Conta-gotas: CMYK e PANTONE mais próximo. Fonte: ColorInfo.h. Dono: A.
use crate::{error::Res, not_ported};

/// `pantone` vazio = sem equivalente próximo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info { pub cmyk: String, pub pantone: String }
/// Cor 0xRRGGBB (o C++ usa COLORREF, que é ao contrário). Guarda a última: o desenho chama a cada movimento do mouse.
pub fn of(_rgb: u32) -> Res<Info> { Err(not_ported!("color_info::of")) }

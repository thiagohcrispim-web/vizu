//! CorelDRAW (CDR/CMX) pela libcdr: PDF vetorial, SVG e imagem. Fonte: CdrVector.h. Dono: A.
//! A libcdr entrega a página ao `vector_sink` pela ponte em C++ de core/native/cdr_shim.cc.
use crate::{dib::Dib, error::Res, not_ported, text::ext_of};
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pt { pub x: f64, pub y: f64 }
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg { Move(Pt), Line(Pt), Curve(Pt, Pt, Pt), Close }
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop { pub offset: f64, pub rgb: u32, pub opacity: f64 }
/// Coordenadas dos degradês em unidades da caixa do objeto, y para baixo.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Paint {
    #[default] None,
    Solid { rgb: u32, opacity: f64 },
    Linear { stops: Vec<Stop>, from: Pt, to: Pt },
    Radial { stops: Vec<Stop>, center: Pt, r: f64 },
}
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke { pub width: f64, pub rgb: u32, pub opacity: f64, pub dash: Vec<f64>, pub cap: u8, pub join: u8 }
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Path { segs: Vec<Seg>, even_odd: bool, fill: Paint, stroke: Option<Stroke> },
    /// RGBA direto; cantos da imagem na página.
    Image { w: u32, h: u32, rgba: Vec<u8>, tl: Pt, tr: Pt, bl: Pt },
}
/// Tamanho e coordenadas em pontos, origem em cima à esquerda.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page { pub w: f64, pub h: f64, pub items: Vec<Item> }
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing { pub pages: Vec<Page> }

pub fn is_cdr(p: &Path) -> bool { matches!(ext_of(p).as_str(), ".cdr" | ".cmx") }

/// Ok sempre traz pelo menos uma página.
pub fn read(_p: &Path) -> Res<Drawing> { Err(not_ported!("cdr::read")) }
pub fn pdf(_d: &Drawing) -> Res<Vec<u8>> { Err(not_ported!("cdr::pdf")) }
pub fn svg(_p: &Page) -> Res<String> { Err(not_ported!("cdr::svg")) }
pub fn raster(_d: &Drawing, _pages: &[usize], _dpi: f64) -> Res<Vec<Dib>> { Err(not_ported!("cdr::raster")) }


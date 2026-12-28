// ui - visual "vidro" (Ui.h): tema, tokens, animação e desenho em Direct2D. Sem janelas: elas ficam na crate do programa.
mod anim;
pub mod kit;
mod painter;
mod surface;
mod theme;
pub use anim::*;
pub use painter::*;
pub use surface::*;
pub use theme::*;

use windows::Win32::{Foundation::POINT, Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F}};
pub type Color = D2D1_COLOR_F;
pub type Rect = D2D_RECT_F;

pub const fn rgba(rgb: u32, a: f32) -> Color {
    Color { r: (rgb >> 16 & 0xFF) as f32 / 255.0, g: (rgb >> 8 & 0xFF) as f32 / 255.0, b: (rgb & 0xFF) as f32 / 255.0, a }
}
pub const fn rgb(c: u32) -> Color { rgba(c, 1.0) }
pub fn mix(a: Color, b: Color, k: f32) -> Color {
    Color { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: a.a + (b.a - a.a) * k }
}
/// Mesma cor com a opacidade multiplicada.
pub fn fade(c: Color, k: f32) -> Color { Color { a: c.a * k, ..c } }
pub const fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect { Rect { left, top, right, bottom } }
pub fn hit(r: &Rect, p: POINT) -> bool { over(r, p.x as f32, p.y as f32) }
pub fn over(r: &Rect, x: f32, y: f32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }

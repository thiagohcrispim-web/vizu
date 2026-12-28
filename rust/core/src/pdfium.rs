//! Motor PDFium: extrai a pdfium.dll do recurso 330 e chama por FFI. Fonte: a parte `Api`/`Engine`/`Render` do PdfPptx.h. Dono: A.
use crate::{dib::Dib, error::Res, not_ported};
use std::path::Path;

/// Uma página de um PDF em memória, no tamanho pedido. O PDFium não aceita duas threads: serialize aqui dentro.
pub fn render(_pdf: &[u8], _page: usize, _w: u32, _h: u32) -> Res<Dib> { Err(not_ported!("pdfium::render")) }
/// Confere se o motor carrega (autoteste). `dll` vazio = o embutido.
pub fn check(_dll: Option<&Path>) -> Res<()> { Err(not_ported!("pdfium::check")) }

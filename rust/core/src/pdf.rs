//! Páginas de PDF como imagem pelo Windows.Data.Pdf. Fonte: Pdf.h. Dono: A.
//! O `pdfrt::Wait` do C++ não existe aqui: o crate `windows` já traz IAsyncOperation (use `join()` ou espere o Status com limite).
use crate::{dib::Dib, error::Res, not_ported};
use windows::Win32::System::Com::IStream;

/// Página `page` (de 0) com lado maior até `cx`, e o total de páginas.
pub fn render(_s: &IStream, _cx: u32, _page: u32) -> Res<(Dib, u32)> { Err(not_ported!("pdf::render")) }

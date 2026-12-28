//! PDF para PowerPoint com texto editável. Fonte: PdfPptx.h. Dono: A.
use crate::{error::Res, not_ported};
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct Stats { pub pages: u32, pub editable: u32, pub images: u32, pub blocks: u32, pub kept_objects: u32, pub engine: bool, pub note: String }

pub fn convert(_src: &Path, _out: &Path, _dll: Option<&Path>) -> Res<Stats> { Err(not_ported!("pdf_pptx::convert")) }

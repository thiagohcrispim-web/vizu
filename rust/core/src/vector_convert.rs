//! CDR/SVG para SVG/EPS pelo Inkscape embutido, com auditoria do resultado. Fonte: VectorConvert.h. Dono: A.
use crate::{error::Res, not_ported, reg};
use std::path::{Path, PathBuf};

pub fn is_input(p: &Path) -> bool { matches!(crate::text::ext_of(p).as_str(), ".cdr" | ".svg") }
/// O executável do motor dentro de `dir`, se o componente estiver lá.
pub fn bundled_engine(_dir: &Path) -> Res<Option<PathBuf>> { Err(not_ported!("vector_convert::bundled_engine")) }
pub fn engine() -> Res<Option<PathBuf>> { Err(not_ported!("vector_convert::engine")) }
pub fn selected() -> bool { reg::edition() == reg::Edition::Ultra }
pub fn available() -> bool { selected() && matches!(engine(), Ok(Some(_))) }
/// Cria `dst` (nunca sobrescreve). `eps` = EPS, senão SVG. `curves` = textos viram curvas.
pub fn convert(_src: &Path, _dst: &Path, _eps: bool, _curves: bool) -> Res<()> { Err(not_ported!("vector_convert::convert")) }

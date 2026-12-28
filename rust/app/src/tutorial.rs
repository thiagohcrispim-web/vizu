//! Fonte: Tutorial.inc.h (VizuTutorial). Dono: C.
use vizu_core::{error::Res, not_ported};

pub fn open() -> Res<()> { Err(not_ported!("tutorial::open")) }
/// Só quando houver função nova que a pessoa ainda não viu.
pub fn at_startup() { pending!("tutorial::at_startup"); }

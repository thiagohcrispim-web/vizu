//! Fonte: Inspect.inc.h (inspeção do sistema; o temporizador é msg::T_INSPECT). Dono: C.
use vizu_core::{error::Res, not_ported};

pub fn start() -> Res<()> { Err(not_ported!("inspect::start")) }
/// Um passo da inspeção, chamado pelo temporizador.
pub fn tick() { pending!("inspect::tick"); }

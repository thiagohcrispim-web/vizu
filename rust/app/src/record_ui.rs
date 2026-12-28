//! Fonte: RecordUi.inc.h (barra de gravação, DesignThumbsRecord; aviso em WM_APP+90). Dono: D.
use vizu_core::{error::Res, not_ported};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State { #[default] Idle, Recording { paused: bool, seconds: u64 }, Saving }
/// Para a ilha.
pub fn state() -> State { State::Idle }
pub fn open_bar() -> Res<()> { Err(not_ported!("record_ui::open_bar")) }
/// Abre a barra, grava ou para (RecordShortcut).
pub fn shortcut() -> Res<()> { Err(not_ported!("record_ui::shortcut")) }
/// Encerrando o Vizu: termina o arquivo que estiver gravando.
pub fn shutdown() {}

//! Fonte: Agenda.inc.h (janela VizuAgenda) e a parte de agenda.txt do Clock.inc.h. Dono: B.
mod data;
pub use data::*;
use vizu_core::{error::Res, not_ported};

/// Abre a janela da Agenda, ou traz para a frente (OpenAgendaWindow).
pub fn open() -> Res<()> { Err(not_ported!("agenda::open")) }
/// Avisos dos compromissos, uma vez por segundo pelo relógio (CheckReminders).
pub fn check_reminders() { pending!("agenda::check_reminders"); }

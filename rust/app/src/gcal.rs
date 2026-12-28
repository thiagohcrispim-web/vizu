//! Fonte: GoogleCal.inc.h (link e cópia em google-agenda, cifrados por vizu_core::sealed). Dono: B.
use vizu_core::{error::Res, not_ported, text::data_path};

/// Na abertura do Vizu, se houver link.
pub fn start() { if data_path(r"google-agenda\link.dat").is_some_and(|p| p.exists()) { pending!("gcal::start"); } }
/// Busca agora, sem mudar o estado na tela (GcalNow).
pub fn now() { pending!("gcal::now"); }
/// Botão Atualizar.
pub fn refresh() { pending!("gcal::refresh"); }
/// Desconecta: apaga o link e a cópia.
pub fn forget() -> Res<()> { Err(not_ported!("gcal::forget")) }
/// `path`: já conferido por vizu_core::ical::link_path.
pub fn connect(_path: &str) -> Res<()> { Err(not_ported!("gcal::connect")) }
/// Linha de estado nas Configurações; vazio = desconectado.
pub fn status() -> String { String::new() }
pub fn add_to(_v: &mut Vec<crate::agenda::Item>, _from: i64, _to: i64) {}

//! Fonte: WallCal.inc.h (VizuWallCalendar). Dono: B.
use vizu_core::{config::cfg, i18n::t};

/// Inicial do dia da semana, 0 = domingo.
pub fn week_letter(d: usize) -> char { t("DSTQQSS", "SMTWTFS", "DLMXJVS").as_bytes()[d] as char }
pub fn enable(on: bool) { if on { pending!("wallcal::enable"); } }
pub fn render() { if cfg().cal_on { pending!("wallcal::render"); } }
/// Volta para a posição gravada (WallCalPlace).
pub fn place() { if cfg().cal_on { pending!("wallcal::place"); } }

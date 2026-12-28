//! Fonte: AiNotch.inc.h (VizuNotch e VizuNotchToast). Dono: B.
use crate::ai_battery;
use std::path::PathBuf;
use vizu_core::{error::Res, not_ported, reg::read_dword};
use windows::{core::{w, PCWSTR}, Win32::Storage::FileSystem::SearchPathW};

pub fn claude_exe() -> Option<PathBuf> {
    let official = ai_battery::home()?.join(r".local\bin\claude.exe");
    if official.exists() { return Some(official); }
    let find = |n: PCWSTR| { let mut b = [0u16; 260]; (unsafe { SearchPathW(None, n, None, Some(&mut b), None) } > 0).then(|| vizu_core::text::path_from_wide(&b)) };
    find(w!("claude.exe")).or_else(|| find(w!("claude.cmd"))) // .cmd: instalação antiga pelo npm
}
/// Terminal que instala o Claude Code e roda o login. Quem digita é a pessoa.
pub fn claude_install_and_login() -> Res<()> { Err(not_ported!("ai_notch::claude_install_and_login")) }
pub fn warn() -> u32 { read_dword("AiWarn", 75).clamp(5, 90) }
pub fn crit() -> u32 { read_dword("AiCrit", 90).min(100).max(warn() + 5) }
/// 0 sempre, 1 ao passar o cursor, 2 oculto.
pub fn show_mode() -> u32 { read_dword("AiShow", 0).min(2) }
/// Anel da semana: 0 não, 1 dentro, 2 fora.
pub fn week_mode() -> u32 { read_dword("AiWeekRing", 0).min(2) }
pub fn enable(on: bool) { if on { pending!("ai_notch::enable"); } }
pub fn render() { if crate::widgets::on(crate::widgets::Kind::Ai) { pending!("ai_notch::render"); } }
/// Relê os ajustes e reposiciona (NotchApply).
pub fn apply() { pending!("ai_notch::apply"); }
pub fn recenter() { pending!("ai_notch::recenter"); }
/// Mesmos números gravados em AiEdge.
pub fn set_edge(_edge: u32) { pending!("ai_notch::set_edge"); }
/// `which`: 0 Claude, 1 ChatGPT. `preview`: amostra pedida nas Configurações.
pub fn toast_show(_which: u32, _kind: u32, _preview: bool) { pending!("ai_notch::toast_show"); }

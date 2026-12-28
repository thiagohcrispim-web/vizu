//! Fonte: ClaudeUi.inc.h (avisos do Claude Code; o texto do settings.json é de vizu_core::claude_hook). Dono: D.
use std::path::PathBuf;
use vizu_core::{error::Res, not_ported};

pub const COPY_ID: usize = 0x565A434C; // dwData do WM_COPYDATA
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice { /** Precisa da pessoa (senão, só terminou). */ pub needs: bool, pub place: String }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied { Ok, /** O arquivo mudou enquanto a pessoa lia. */ Changed }

/// settings.json do Claude Code. CLAUDE_CONFIG_DIR muda a pasta .claude de lugar.
pub fn settings_path() -> Option<PathBuf> {
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| crate::ai_battery::home().map(|h| h.join(".claude")))?;
    Some(dir.join("settings.json"))
}
pub fn on() -> bool { pending!("claude_ui::on"); false }
/// O trecho que será acrescentado, para a pessoa ler antes. Não grava nada.
pub fn plan() -> Res<String> { Err(not_ported!("claude_ui::plan")) }
/// Grava exatamente o que plan() mostrou.
pub fn apply() -> Res<Applied> { Err(not_ported!("claude_ui::apply")) }
/// Desligar, redefinir e desinstalar: tira só o trecho do Vizu. Sem o arquivo, não há o que tirar.
pub fn undo() -> Res<()> { if settings_path().is_none_or(|p| !p.exists()) { return Ok(()); } Err(not_ported!("claude_ui::undo")) }
/// "Vizu.exe /claude-aviso": sem janela e sem escrever na saída (o Claude leria).
pub fn hook_run() { pending!("claude_ui::hook_run"); }
/// WM_COPYDATA de outro processo: `data` não é confiável.
pub fn arrived(id: usize, _data: &[u8]) { if id == COPY_ID { pending!("claude_ui::arrived"); } }
/// O aviso que está na tela agora.
pub fn notice() -> Option<Notice> { None }

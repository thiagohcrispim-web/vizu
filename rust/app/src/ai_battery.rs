//! Fonte: AiBattery.inc.h (uso de IA, bateria dos aparelhos, leituras em segundo plano). Dono: B.
use std::path::PathBuf;
use vizu_core::{error::Res, not_ported};

/// Pasta da pessoa (USERPROFILE), onde ficam .claude e .codex (AiHome).
pub fn home() -> Option<PathBuf> { std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()).map(Into::into) }
/// Seção da bateria no relatório da inspeção (BatDiagMarkdown).
pub fn diag_markdown() -> Res<String> { Err(not_ported!("ai_battery::diag_markdown")) }

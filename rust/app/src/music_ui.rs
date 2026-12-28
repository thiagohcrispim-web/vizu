//! Fonte: MusicUi.inc.h (widget de música) e o atalho Tocar/pausar (PlayShortcut do Vizu.cpp 3110-3115). Dono: B.
use vizu_core::{error::Res, not_ported};

/// Atalho: o player que o widget e a ilha mostram; sem nenhum, a tecla de mídia do Windows.
pub fn play_pause() -> Res<()> { Err(not_ported!("music_ui::play_pause")) }
/// Liga o motor enquanto o widget ou a ilha precisar (MusicSync).
pub fn sync() { pending!("music_ui::sync"); }

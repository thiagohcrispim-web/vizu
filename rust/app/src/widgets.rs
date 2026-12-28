//! Fonte: Widgets.inc.h (VizuWidget: disco, desempenho, bateria, música). Dono: B.
pub mod kit;
use crate::{ai_notch, island};
use vizu_core::{config::lite, reg::read_bool};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Disk, Perf, Ai, Bat, Music }
impl Kind {
    pub const ALL: [Self; 5] = [Self::Disk, Self::Perf, Self::Ai, Self::Bat, Self::Music];
    /// Chave liga/desliga, também prefixo da posição (X e Y).
    pub fn key(self) -> &'static str { match self { Self::Disk => "DiskWidget", Self::Perf => "PerfWidget", Self::Ai => "AiWidget", Self::Bat => "BatWidget", Self::Music => "MusicWidget" } }
}
pub fn on(k: Kind) -> bool { !lite() && read_bool(k.key(), false) }
/// Cria ou fecha a janela; quem chama grava a chave antes.
pub fn enable(k: Kind, on: bool) {
    if k == Kind::Ai { return ai_notch::enable(on && !lite()); }
    if on { pending!("widgets::enable"); }
}
pub fn dock(_k: Kind, _on: bool) { pending!("widgets::dock"); }
pub fn render_all() {
    if Kind::ALL.into_iter().any(on) { pending!("widgets::render_all"); }
    island::render_all();
}
/// Na abertura: tudo o que está ligado, e a ilha.
pub fn start() { for k in Kind::ALL { enable(k, on(k)); } island::sync(); }

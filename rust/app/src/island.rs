//! Fonte: Island.inc.h (janela, sombra, animação, monitores). Dono: B.
use vizu_core::{config::lite, island_live::{Edge, Place}, reg::{read_bool, read_dword, read_str, write_dword, write_str}};
use windows::Win32::Graphics::Gdi::HMONITOR;

pub fn on() -> bool { !lite() && read_bool("Island", false) }
/// Mostra atividades com a ilha fechada.
pub fn live() -> bool { read_bool("IslandLive", true) }
/// Tamanho em %, de 80 a 120.
pub fn size() -> u32 { read_dword("IslandSize", 100).clamp(80, 120) }
/// Pílula solta em vez de Notch colado na borda.
pub fn pill() -> bool { read_dword("IslandForm", 0) == 1 }
/// Some sozinha (padrão na Pílula).
pub fn hides() -> bool { read_bool("IslandHide", pill()) }
/// Lugar gravado. Durante o arraste, Island.inc.h usa outro: quem porta acrescenta aqui.
pub fn place() -> Place {
    let edge = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right][read_dword("IslandEdge", 0).min(3) as usize];
    Place { edge, pos: read_dword("IslandPos", 500).min(1000) as i32 }
}
pub fn save_place(p: Place) { write_dword("IslandEdge", p.edge as u32); write_dword("IslandPos", p.pos as u32); }
/// 0 lenta, 1 normal, 2 rápida.
pub fn speed() -> u32 { read_dword("IslandSpeed", 1).min(2) }
/// Relê IslandSpeed sem dar salto no que está em movimento.
pub fn apply_speed() { if on() { pending!("island::apply_speed"); } }

/// Cria, fecha ou move conforme os ajustes (IslandSync).
pub fn sync() { if on() { pending!("island::sync"); } }
pub fn render_all() { if on() { pending!("island::render_all"); } }
/// Mostra a ilha escondida por um instante.
pub fn peek(_ms: u32) { if on() { pending!("island::peek"); } }
/// Aviso (Claude): aparece mesmo escondida.
pub fn alert(_ms: u32) { if on() { pending!("island::alert"); } }
/// false = fica fora da gravação de tela.
pub fn show_in_capture(_show: bool) { if on() { pending!("island::show_in_capture"); } }
/// Altura que a ilha fechada ocupa no topo do monitor (0 = não há ilha nele).
pub fn room(_m: HMONITOR) -> i32 { if on() { pending!("island::room"); } 0 }

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor { pub handle: HMONITOR, pub dev: String, pub primary: bool, pub x: i32 }
impl Monitor {
    fn key(&self) -> &str { if self.primary { "principal" } else { &self.dev } } // "principal" acompanha a troca do monitor principal
    pub fn chosen(&self) -> bool { read_str("IslandMonitors", "principal").split(';').any(|k| k == self.key()) }
}
/// O principal primeiro, depois da esquerda para a direita.
pub fn monitors() -> Vec<Monitor> { pending!("island::monitors"); vec![] }
/// Pelo menos um fica escolhido; os que estão fora da tomada continuam na lista.
pub fn toggle_monitor(i: usize) {
    let all = monitors();
    let Some(m) = all.get(i) else { return };
    let saved = read_str("IslandMonitors", "principal");
    let mut keys: Vec<&str> = saved.split(';').filter(|k| !k.is_empty()).collect();
    if !m.chosen() { keys.push(m.key()); }
    else if all.iter().filter(|m| m.chosen()).count() < 2 { return; }
    else { keys.retain(|k| *k != m.key()); }
    write_str("IslandMonitors", &keys.join(";"));
}
/// A ilha mostra a música agora (ou pode mostrar a qualquer momento).
pub fn wants_music() -> bool { on() && live() }
/// Há uma ilha neste monitor.
pub fn on_monitor(_m: HMONITOR) -> bool { false }
/// O trilho de IA na mesma borda não cobre a ilha: vai para o lado mais perto em que cabe. `c`: centro pedido; `rail`: comprimento dele.
pub fn out_of_way(edge: Edge, lo: i32, hi: i32, rail: i32, s: f32, c: i32) -> i32 { step_aside(place(), size(), edge, lo, hi, rail, s, c) }
#[allow(clippy::too_many_arguments)]
fn step_aside(p: Place, size: u32, edge: Edge, lo: i32, hi: i32, rail: i32, s: f32, c: i32) -> i32 {
    if p.edge != edge { return c; }
    let half = (if edge.side() { 45.0 } else { 160.0 } * s * size as f32 / 100.0) as i32;
    let (mid, away) = ((lo + (hi - lo) * p.pos / 1000).min(hi - half).max(lo + half), rail / 2 + half);
    if (c - mid).abs() >= away { return c; }
    let (before, after) = (mid - away - rail / 2 >= lo, mid + away + rail / 2 <= hi);
    if (c < mid && before) || !after { mid - away } else { mid + away }
}

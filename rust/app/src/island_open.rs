//! Fonte: IslandOpen.inc.h (a ilha aberta: abas e blocos do Início). Dono: B.
use vizu_core::{i18n::t, reg::{read_bool, read_dword, read_str, write_dword, write_str}};

const HOME: &str = "M3 10.5L12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-7H9v7H4a1 1 0 0 1-1-1z";
const MUSIC: &str = "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0a3 3 0 1 1 6 0M21 16a3 3 0 1 1-6 0a3 3 0 1 1 6 0";
const AGENDA: &str = "M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM16 2v4M8 2v4M3 10h18";
const FILES: &str = "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z";
const AI: &str = "M21 12a9 9 0 1 1-4.5-7.8M12 8l1.2 2.8L16 12l-2.8 1.2L12 16l-1.2-2.8L8 12l2.8-1.2z";
/// Ícones Feather das abas: Início, Música, Agenda, Arquivos, IA.
pub const TAB_ICONS: [&str; 5] = [HOME, MUSIC, AGENDA, FILES, AI];
pub fn tab_name(i: usize) -> &'static str { [t("Início", "Home", "Inicio"), t("Música", "Music", "Música"), "Agenda", t("Arquivos", "Files", "Archivos"), t("IA", "AI", "IA")][i] }
fn tabs() -> u32 { match read_dword("IslandTabs", 31) & 31 { 0 => 31, v => v } }
pub fn tab_on(i: usize) -> bool { tabs() >> i & 1 != 0 }
/// Pelo menos uma fica ligada.
pub fn toggle_tab(i: usize) { let v = tabs() ^ 1 << i; if v != 0 { write_dword("IslandTabs", v); } }

// Blocos do Início: até 3, na ordem em que foram escolhidos (IslandBlocks, nomes separados por ponto e vírgula).
const KEYS: [&str; 6] = ["hora", "agenda", "musica", "foco", "pc", "ia"];
const MAX_BLOCKS: usize = 3;
pub const BLOCK_ICONS: [&str; 6] = ["M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M12 6v6l4 2", AGENDA, MUSIC,
    "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0", "M22 12h-4l-3 9L9 3l-3 9H2", AI];
pub fn block_name(i: usize) -> &'static str {
    [t("Hora", "Time", "Hora"), "Agenda", t("Música", "Music", "Música"), t("Foco", "Focus", "Foco"), t("Estado do PC", "PC status", "Estado del PC"), t("Uso de IA", "AI usage", "Uso de IA")][i]
}
pub fn blocks() -> Vec<usize> {
    let mut r = vec![];
    for k in read_str("IslandBlocks", "hora;agenda;musica").split(';') {
        if let Some(i) = KEYS.iter().position(|x| *x == k).filter(|i| !r.contains(i) && r.len() < MAX_BLOCKS) { r.push(i); }
    }
    if r.is_empty() { vec![0, 1, 2] } else { r }
}
/// Tira, ou põe no fim; com 3 escolhidos é preciso tirar um antes.
pub fn toggle_block(i: usize) {
    let mut v = blocks();
    if let Some(at) = v.iter().position(|x| *x == i) { if v.len() > 1 { v.remove(at); } } else if v.len() < MAX_BLOCKS { v.push(i); }
    write_str("IslandBlocks", &v.iter().map(|b| KEYS[*b]).collect::<Vec<_>>().join(";"));
}
/// Abre ao passar o cursor (senão, ao clicar).
pub fn hover() -> bool { read_bool("IslandOpen", true) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn abas_e_blocos() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        assert_eq!(blocks(), [0, 1, 2]);
        toggle_block(5); // já há 3
        toggle_block(1);
        toggle_block(5);
        assert_eq!((blocks(), read_str("IslandBlocks", "")), (vec![0, 2, 5], "hora;musica;ia".into()));
        for i in 0..5 { toggle_tab(i); }
        assert!(tab_on(4) && !tab_on(0)); // a última não sai
    }
}

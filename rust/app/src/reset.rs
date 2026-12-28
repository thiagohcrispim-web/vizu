// reset.rs - "Redefinir ajustes" (ResetSettings do Vizu.cpp): apaga só os ajustes. Ficam: agenda, arquivos da ilha e pastas
// (são arquivos), idioma, edição, aceite dos relatórios, programas do menu do Alt, tutorial já visto e recorde do jogo.
// Ajuste novo no programa: acrescente a chave aqui e em docs/AJUSTES-E-CHAVES.md.
use crate::{claude_ui, presets};
use vizu_core::reg;

const KEYS: &[&str] = &[
        "SpacePreview", "ColorPicker", "AltButtons", "AltDelay", "JpgQuality", "WebpQuality", "ConvertDpi", "PdfUncompressed", "VectorTextPaths", "TempPermanent",
        "Theme2", "NeonColor", "AnimSpeed", "UiFont", "TrayIcon", "AutoUpdate", "SettingsW", "SettingsH", "RainEnabled", "RainColor", "RainOpacity", "RainCycleMs",
        "RainHeadRatio", "RainCharset", "RainFps", "RainCustomChars", "EyeOn", "EyeGrid", "EyeSize", "WallClock", "WallClockGlass", "WallClockColors", "WallClockColor1",
        "WallClockColor2", "WallClockColor3", "WallClockOpacity", "WallClockSize", "WallClockFont", "WallClockFontWeight", "WallClockFontItalic", "WallCalendar",
        "WallCalBox", "WallCalOpacity", "WallCalNumbers", "WallCalScale", "WallCalX", "WallCalY", "ClockOn", "ClockFont", "ClockSize", "ClockScale", "ClockDocked",
        "ClockX", "ClockY", "DockX", "ClockApp", "ClockChat", "ClockOcr", "ClockRec", "ClockClean", "ClockTheft", "ClockPomo", "ClockAgenda", "PomoTimes", "PomoColors",
        "OcrOn", "OcrJoin", "OcrHotkey", "CleanHotkey", "RecHotkey", "AgendaHotkey", "FocusHotkey", "PlayHotkey", "SettingsHotkey", "ClipOn", "ClipIgnore", "ClipHotkey",
        "CleanAgeDays", "CleanRecycle", "RecHide", "RecMic", "RecSystemAudio", "Island", "IslandForm", "IslandOpen", "IslandSize", "IslandLive", "IslandDrop",
        "IslandMonitors", "IslandSpeed", "IslandTabs", "IslandBlocks", "IslandEdge", "IslandPos", "IslandHide", "DiskWidget", "DiskWidgetX", "DiskWidgetY", "DiskLimit",
        "DiskWarn", "DiskAll", "PerfWidget", "PerfWidgetX", "PerfWidgetY", "PerfDocked", "PerfDockX", "BatWidget", "BatWidgetX", "BatWidgetY", "BatDocked", "BatDockX",
        "MusicWidget", "MusicWidgetX", "MusicWidgetY", "MusicDocked", "MusicDockX", "MusicCompact", "AiWidget", "AiEdge", "AiPos", "AiMonX", "AiMonY", "AiSize",
        "AiShow", "AiShowLeft", "AiWarn", "AiCrit", "AiWeekRing", "AiHideFull", "AiResetNotify", "AiResetSound",
];
pub fn run() {
    if let Err(e) = claude_ui::undo() { vizu_core::diag::log(&format!("redefinir: avisos do Claude não foram tirados: {e}")); }
    for k in KEYS { reg::delete(k); }
    reg::write_dword("SettingsPreset", presets::PENDING_DESIGN); // como numa instalação nova: load() aplica o estilo Designer
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apaga_so_os_ajustes() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        for k in ["Theme2", "IslandHide", "Language", "Edition", "GameBest"] { reg::write_dword(k, 7); }
        run();
        assert_eq!(["Theme2", "IslandHide", "Language", "Edition", "GameBest"].map(|k| reg::read_dword(k, 0)), [0, 0, 7, 7, 7]);
        assert_eq!(reg::read_dword("SettingsPreset", 0), 100);
        assert_eq!(KEYS.iter().collect::<std::collections::HashSet<_>>().len(), KEYS.len());
    }
}

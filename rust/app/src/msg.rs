// msg.rs - números de mensagens, temporizadores e atalhos da janela principal: os mesmos do C++ (uma versão conversa com a outra).
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

// Janela principal (VizuWnd)
/// Prévia carregada; o dono (preview.rs) define a caixa do LPARAM.
pub const LOADED: u32 = WM_APP + 1;
pub const CONV_PROGRESS: u32 = WM_APP + 2;
pub const CONV_DONE: u32 = WM_APP + 3;
pub const OPEN_SETTINGS: u32 = WM_APP + 4;
pub const UPDATE_FOUND: u32 = WM_APP + 5;
pub const UPDATE_NONE: u32 = WM_APP + 6;
pub const UPDATE_PROGRESS: u32 = WM_APP + 7;
pub const UPDATE_READY: u32 = WM_APP + 8;
pub const OPEN_CLEAN: u32 = WM_APP + 9;
pub const TRAY: u32 = WM_APP + 40;

// WM_TIMER da janela principal
pub const T_REFRESH: usize = 1;
pub const T_FLASH: usize = 2;
pub const T_ALT: usize = 3;
pub const T_TOAST: usize = 4; // na janela do aviso
pub const T_SEL: usize = 5;
pub const T_ANIM: usize = 6;
pub const T_UPDATE: usize = 7;
pub const T_FOCUS_POLL: usize = 8;
pub const T_INSPECT: usize = 0x7A20;

// WM_HOTKEY: 1 a 13 são as teclas da prévia (hotkeys.rs); as globais ficam em global_keys.rs
pub const HOT_OCR: i32 = 77;
pub const HOT_CLEAN: i32 = 78;
pub const HOT_REC: i32 = 79;
pub const HOT_AGENDA: i32 = 80;
pub const HOT_FOCUS: i32 = 81;
pub const HOT_PLAY: i32 = 82;
pub const HOT_SETTINGS: i32 = 83;
pub const HOT_CLIP: i32 = 84;

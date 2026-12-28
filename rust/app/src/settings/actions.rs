// actions.rs - o que cada controle das Configurações faz (SettingsAction), deslizantes, histórico de páginas e captura de atalho.
// Nenhuma função daqui segura o estado (with) ao chamar o Windows ou outro módulo: quase tudo volta para a janela na mesma hora.
use super::{ask_text::{ask, wipe}, view::key_index, *};
use crate::{ai_notch, autostart, claude_ui::{self, Applied}, clean_ui, clipboard, clock::{self, FontChoice}, game, gcal, hearts, hotkeys, inspect, island, island_files, island_open, presets, rain, record_ui, theme, tray, tutorial, updater, wallcal, widgets::{self, Kind}};
use vizu_core::{clip_store, config::{self, cfg, Config, ANIM_RATE}, diag, i18n, ical, island_live::{Edge, Place}, reg::{self, read_bool, read_str, write_bool, write_str}, text::{data_path, hs}, ui::{set_anim_speed, ThemeMode}};
use windows::Win32::{System::Com::CoTaskMemFree, UI::{Controls::Dialogs::*, Shell::*}};

pub const RING_APPS: usize = 8;
/// Nome no registro do programa de cada espaço do menu radial.
pub fn ring_app(i: usize) -> String { format!("RingApp{i}") }

// ---------- pastas.txt (Novo > Pastas Padrão): uma por linha; "Links\Fontes" cria subpasta ----------
fn folders_file() -> Option<std::path::PathBuf> {
    let p = data_path("pastas.txt")?;
    if !p.exists() { let _ = std::fs::write(&p, "\u{FEFF}Edit\r\nLinks\r\nPreview\r\n"); } // UTF-8 com BOM (o Bloco de Notas abre certo)
    Some(p)
}
fn parse_folders(txt: &str) -> Vec<String> {
    let edge = [' ', '\t', '\\', '/'];
    let v: Vec<String> = txt.trim_start_matches('\u{FEFF}').split(['\r', '\n']).map(|l| l.trim_matches(edge)).filter(|l| !l.is_empty() && !l.contains([':', '*', '?', '"', '<', '>', '|']) && !l.contains("..")).map(Into::into).collect();
    if v.is_empty() { ["Edit", "Links", "Preview"].map(Into::into).into() } else { v }
}
pub fn folder_names() -> Vec<String> { parse_folders(&folders_file().and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b[..b.len().min(16383)]).into_owned()).unwrap_or_default()) }

// ---------- deslizantes: id = botão "menos" (id + 1 = "mais"); as setas do teclado andam um passo ----------
#[derive(Clone, Copy)]
pub struct Slider { pub id: i32, pub lo: i32, pub hi: i32, pub step: i32 }
const SLIDERS: [(i32, i32, i32, i32); 14] = [(DELAY_MINUS, 150, 3000, 50), (QUAL_MINUS, 50, 100, 1), (WEBP_MINUS, 30, 100, 5), (DISK_LIM_MINUS, 5, 30, 5), (AI_WARN_MINUS, 5, 90, 5),
    (AI_CRIT_MINUS, 10, 100, 5), (WC_OP_MINUS, 10, 100, 10), (WC_SIZE_MINUS, 1, 100, 5), (CAL_OP_MINUS, 0, 90, 5), (EYE_SIZE_MINUS, 30, 100, 10),
    (RAIN_OPACITY_MINUS, 5, 60, 5), (RAIN_CYCLE_MINUS, 10, 40, 5), (RAIN_HEAD_MINUS, 0, 60, 5), (ISLE_SIZE_MINUS, 80, 120, 5)];
pub fn slider_for(id: i32) -> Option<Slider> { SLIDERS.iter().find(|e| id == e.0 || id == e.0 + 1).map(|&(id, lo, hi, step)| Slider { id, lo, hi, step }) }
pub fn slider_get(id: i32) -> i32 {
    let c = cfg();
    (match id {
        DELAY_MINUS => c.alt_delay,
        QUAL_MINUS => c.quality,
        WEBP_MINUS => c.webp_quality,
        DISK_LIM_MINUS => read_dword("DiskLimit", 10),
        AI_WARN_MINUS => ai_notch::warn(),
        AI_CRIT_MINUS => ai_notch::crit(),
        WC_OP_MINUS => c.wc_opacity,
        WC_SIZE_MINUS => c.wc_size,
        CAL_OP_MINUS => c.cal_opacity,
        EYE_SIZE_MINUS => c.eye_size,
        RAIN_OPACITY_MINUS => c.rain_opacity,
        RAIN_CYCLE_MINUS => c.rain_cycle_ms / 1000,
        ISLE_SIZE_MINUS => island::size(),
        _ => c.rain_head_ratio,
    }) as i32
}
pub fn slider_snap(d: &Slider, v: f32) -> i32 {
    let lo = if d.id == AI_CRIT_MINUS { ai_notch::warn() as i32 + 5 } else { d.lo }; // o crítico fica sempre acima do de atenção
    ((v / d.step as f32).round() as i32 * d.step).min(d.hi).max(lo)
}
fn change(f: impl FnOnce(&mut Config)) { config::update(f); config::save(); }
/// Chuva: a configuração nova vale na hora e o tema reaplica o fundo.
fn change_rain(f: impl FnOnce(&mut Config)) { config::update(f); rain::update_config(theme::rain_config()); config::save(); theme::apply(); }
fn change_wall(f: impl FnOnce(&mut Config)) { change(f); theme::wall_apply(); }
/// A ilha mostra a mudança; escondida, aparece e depois se esconde.
fn show_island() { if island::hides() { island::peek(2500); } else { island::render_all(); } }
fn slider_put(id: i32, v: i32) { // grava nas mesmas chaves de antes e aplica na hora
    let n = v as u32;
    match id {
        DELAY_MINUS => { change(|c| c.alt_delay = n); hotkeys::update(); }
        QUAL_MINUS => change(|c| c.quality = n),
        WEBP_MINUS => change(|c| c.webp_quality = n),
        DISK_LIM_MINUS => { write_dword("DiskLimit", n); widgets::render_all(); }
        AI_WARN_MINUS => { write_dword("AiWarn", n); if ai_notch::crit() < n + 5 { write_dword("AiCrit", n + 5); } ai_notch::apply(); }
        AI_CRIT_MINUS => { write_dword("AiCrit", n); ai_notch::apply(); }
        WC_OP_MINUS => change_wall(|c| c.wc_opacity = n),
        WC_SIZE_MINUS => change_wall(|c| c.wc_size = n),
        CAL_OP_MINUS => { change(|c| c.cal_opacity = n); wallcal::render(); }
        EYE_SIZE_MINUS => change_wall(|c| c.eye_size = n),
        ISLE_SIZE_MINUS => { write_dword("IslandSize", n); show_island(); ai_notch::render(); }
        RAIN_OPACITY_MINUS => change_rain(|c| c.rain_opacity = n),
        RAIN_CYCLE_MINUS => change_rain(|c| c.rain_cycle_ms = n * 1000),
        RAIN_HEAD_MINUS => change_rain(|c| c.rain_head_ratio = n),
        _ => {}
    }
}
pub fn slider_commit(id: i32, v: i32) { // soltou o deslizante
    if v == slider_get(id) { return; }
    touch_preset(id); slider_put(id, v); saved(t("Salvo", "Saved", "Guardado"));
}
/// Opções que os estilos de uso definem: mexer numa delas passa o seletor para Personalizado.
fn preset_option(id: i32) -> bool {
    matches!(id, TOG_SPACE | TOG_PICKER | TOG_ALT | DELAY_MINUS | DELAY_PLUS | DPI72 | DPI300 | PDF_SMALL | PDF_RAW | VEC_TEXT | VEC_CURVES | QUAL_MINUS | QUAL_PLUS | WEBP_MINUS | WEBP_PLUS | CLOCK_ON | THEFT_ON | FOCO_ON
        | AGENDA_ON | TOG_CLOCK_CLEAN | TOG_TEMP_DEL | TOG_CLEAN_BIN | TOG_DISK_W | TOG_PERF_W | TOG_AI_W | TOG_BAT_W | TOG_MUSIC_W | TOG_ISLE | OCR_ON | TOG_OCR_BTN | TOG_CHAT | TOG_REC_BTN | TOG_AUTO | TOG_TRAY | TOG_UPDATE | WADD0..=WADD_LAST)
}
fn touch_preset(id: i32) { if preset_option(id) { presets::touched(); } }

// ---------- voltar e avançar entre as páginas ----------
impl State {
    fn show(&mut self, e: Visit) {
        (self.nav, self.page, self.scroll, self.searching, self.page_t0) = (e.nav, e.page, e.scroll, false, anim_ms());
        self.query.clear();
        // o foco do teclado acompanha a página (e fica no botão Voltar ou Avançar enquanto ele responder)
        if self.focus != 0 && !(self.focus == NAV_BACK && self.hist_at > 0) && !(self.focus == NAV_FWD && self.hist_at + 1 < self.hist.len()) { self.focus = if e.page != 0 { BACK } else { NAV0 + e.nav }; }
    }
    fn go(&mut self, nav: i32, page: i32) { // página nova; a rolagem da atual fica guardada
        if self.hist.is_empty() { self.hist.push(Visit { nav: self.nav, page: self.page, scroll: 0.0 }); self.hist_at = 0; }
        self.hist[self.hist_at].scroll = self.scroll;
        if nav != self.nav || page != self.page {
            self.hist.truncate(self.hist_at + 1);
            self.hist.push(Visit { nav, page, scroll: 0.0 });
            self.hist_at += 1;
        }
        self.show(Visit { nav, page, scroll: 0.0 });
    }
    fn step_page(&mut self, d: i32) { // -1 = voltar, 1 = avançar
        if !self.can_step(d) { return; }
        if self.query.is_empty() { self.hist[self.hist_at].scroll = self.scroll; self.hist_at = self.hist_at.wrapping_add_signed(d as isize); }
        let e = self.hist.get(self.hist_at).copied().unwrap_or(Visit { nav: self.nav, page: self.page, scroll: 0.0 }); // na busca, voltar só sai da busca
        self.show(e);
    }
    /// Abre ou fecha a confirmação; pelo teclado o foco vai para Cancelar e depois volta.
    pub fn ask(&mut self, what: Option<Ask>) {
        if what.is_some() { self.ask_from = self.focus; if self.focus != 0 { self.focus = UNINST_NO; } } else { if self.focus != 0 { self.focus = self.ask_from; } self.ask_from = 0; }
        self.ask = what;
    }
}
fn stop_capture() { let c = with(|s| s.cap); if c != 0 { capture(c); } }
pub fn go(nav: i32, page: i32) { stop_capture(); with(|s| s.go(nav, page)); }
fn step(d: i32) { if with(|s| s.can_step(d)) { stop_capture(); with(|s| s.step_page(d)); } }

// ---------- captura de atalho ----------
/// Entra (ou sai) do modo "aperte o atalho".
pub fn capture(id: i32) {
    let on = with(|s| { s.refused = None; s.cap = if s.cap == id { 0 } else { id }; s.cap != 0 });
    if on { global_keys::unregister(); } else { global_keys::register(); } // o atalho atual também pode ser escolhido
}
fn set_key(i: usize, k: u32) -> bool {
    let r = global_keys::set(i, k);
    with(|s| s.refused = r.err().map(|c| (i, k, c)));
    r.is_ok()
}
/// Tecla durante a captura. Esc cancela; Backspace/Delete sem modificador volta ao padrão. false: não estava capturando.
pub fn capture_key(vk: VIRTUAL_KEY) -> bool {
    let id = with(|s| s.cap);
    let Some(at) = key_index(id) else { return false };
    if matches!(vk, VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LSHIFT | VK_RSHIFT) { return true; } // espera a tecla principal
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let m = [(MOD_CONTROL, down(VK_CONTROL)), (MOD_ALT, down(VK_MENU)), (MOD_SHIFT, down(VK_SHIFT)), (MOD_WIN, down(VK_LWIN) || down(VK_RWIN))].iter().filter(|x| x.1).fold(0, |a, x| a | x.0.0);
    match vk {
        VK_ESCAPE if m == 0 => capture(id),
        VK_BACK | VK_DELETE if m == 0 => { with(|s| s.cap = 0); set_key(at, KEYS[at].def); }
        _ if m & (MOD_CONTROL | MOD_ALT | MOD_WIN).0 == 0 && !(VK_F1.0..=VK_F24.0).contains(&vk.0) => {} // letra sozinha atrapalharia a digitação: exige Ctrl, Alt ou Win
        _ => { with(|s| s.cap = 0); set_key(at, m << 16 | vk.0 as u32); }
    }
    true
}

// ---------- caixinhas ----------
/// "chatgpt.com" vira https://chatgpt.com; caminho de programa ou outro esquema fica como está.
fn normalize_target(v: &str) -> String {
    let v = v.trim_matches([' ', '\t', '"']);
    if v.is_empty() { return "https://chatgpt.com".into(); }
    let path = v.contains('\\') || v.chars().nth(1) == Some(':');
    if path || v.contains("://") || v.starts_with("mailto:") { v.into() } else { format!("https://{v}") }
}
fn edit_chat_button() {
    let Some(v) = ask(window(), t("Editar botão", "Edit button", "Editar botón"), t("Site (ou programa) que o botão do relógio abre:", "Site (or program) the clock button opens:", "Sitio (o programa) que abre el botón del reloj:"),
        t("Em branco volta para o ChatGPT.", "Leave blank to go back to ChatGPT.", "En blanco vuelve a ChatGPT."), &clock::opts().app, false) else { return };
    clock::update(|o| o.app = normalize_target(&v));
    clock::render();
}
fn message(text: &str, title: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT { unsafe { MessageBoxW(window(), &hs(text), &hs(title), style) } }
/// Link iCal do Google Agenda: aparece coberto, como senha, e nunca é mostrado de volta.
fn edit_google_link() {
    let name = t("Google Agenda", "Google Calendar", "Google Calendar");
    let Some(mut link) = ask(window(), name, t("Cole o endereço secreto no formato iCal (https://…/basic.ics):", "Paste the secret address in iCal format (https://…/basic.ics):", "Pega la dirección secreta en formato iCal (https://…/basic.ics):"),
        t("No Google Agenda: Configurações › sua agenda › Integrar agenda.", "In Google Calendar: Settings › your calendar › Integrate calendar.", "En Google Calendar: Configuración › tu calendario › Integrar calendario."), "", true) else { return };
    let path = ical::link_path(&link);
    wipe(&mut link);
    match path {
        Err(e) => app::show(Err(e)),
        Ok(None) => { message(t("Este não é o endereço iCal do Google Agenda.\n\nEle começa com https://calendar.google.com/calendar/ical/ e termina com .ics.", "This isn't a Google Calendar iCal address.\n\nIt starts with https://calendar.google.com/calendar/ical/ and ends with .ics.",
            "Esta no es la dirección iCal de Google Calendar.\n\nEmpieza con https://calendar.google.com/calendar/ical/ y termina con .ics."), name, MB_ICONINFORMATION); }
        Ok(Some(mut p)) => {
            let r = gcal::connect(&p);
            wipe(&mut p);
            if let Err(e) = r {
                diag::log(&format!("Google Agenda: link não guardado: {e}"));
                message(t("Não foi possível guardar o link cifrado neste PC. Nada foi salvo.", "Couldn't store the encrypted link on this PC. Nothing was saved.", "No se pudo guardar el enlace cifrado en este PC. No se guardó nada."), name, MB_ICONWARNING);
            }
        }
    }
}
fn join_apps(list: &str) -> String {
    let (mut v, mut n) = (String::new(), 0);
    for a in clip_store::split_apps(list) {
        let add = format!("{}{a}", if v.is_empty() { "" } else { "; " });
        let len = add.encode_utf16().count();
        if n + len < 250 { v += &add; n += len; }
    }
    v
}
/// Programas que a pessoa não quer no histórico, além dos quatro que ficam sempre de fora.
fn edit_clip_apps() {
    let Some(v) = ask(window(), t("Programas ignorados", "Ignored programs", "Programas ignorados"), t("Outros programas, separados por ponto e vírgula (ex.: banco.exe):", "Other programs, separated by semicolons (e.g. bank.exe):", "Otros programas, separados por punto y coma (ej.: banco.exe):"),
        t("KeePass, KeePassXC, 1Password e Bitwarden já ficam sempre de fora.", "KeePass, KeePassXC, 1Password and Bitwarden are always left out.", "KeePass, KeePassXC, 1Password y Bitwarden siempre quedan fuera."), &read_str("ClipIgnore", ""), false) else { return };
    write_str("ClipIgnore", &join_apps(&v));
}
fn swap_rgb(c: u32) -> COLORREF { COLORREF((c & 255) << 16 | c & 0xFF00 | c >> 16 & 255) } // 0xRRGGBB <-> COLORREF
/// Seletor de cor do Windows (0xRRGGBB); None = cancelou. As cores personalizadas ficam guardadas enquanto o Vizu estiver aberto.
fn pick_color(now: u32, presets: &[u32]) -> Option<u32> {
    thread_local! { static CUSTOM: Cell<[COLORREF; 16]> = const { Cell::new([COLORREF(0); 16]) }; }
    let mut custom = CUSTOM.get();
    for (d, c) in custom.iter_mut().zip(presets) { *d = swap_rgb(*c); }
    let mut cc = CHOOSECOLORW { lStructSize: size_of::<CHOOSECOLORW>() as u32, hwndOwner: window().unwrap_or_default(), lpCustColors: custom.as_mut_ptr(), Flags: CC_FULLOPEN | CC_RGBINIT, rgbResult: swap_rgb(now), ..Default::default() };
    let ok = unsafe { ChooseColorW(&mut cc) }.as_bool();
    CUSTOM.set(custom);
    ok.then(|| swap_rgb(cc.rgbResult.0).0)
}
/// Só a fonte (e o peso): o tamanho não é usado.
fn pick_face(face: String, weight: u32, italic: bool) -> Option<FontChoice> {
    clock::pick_font(window()?, &FontChoice { face, px: 0, weight, italic }).unwrap_or_else(|e| { app::show(Err(e)); None })
}
fn show_in_folder() {
    let Ok(exe) = std::env::current_exe() else { return };
    unsafe {
        let mut id = std::ptr::null_mut();
        if SHParseDisplayName(&hs(&exe.to_string_lossy()), None, &mut id, 0, None).is_ok() { let _ = SHOpenFolderAndSelectItems(id, None, 0); CoTaskMemFree(Some(id as _)); }
    }
}
fn flip(name: &str, def: bool) -> bool { let v = !read_bool(name, def); write_bool(name, v); v }
fn toggle_widget(k: Kind) { let on = !widgets::on(k); write_bool(k.key(), on); widgets::enable(k, on); }
/// Desligado, só guarda onde o widget vai aparecer; ligado, muda na hora.
fn toggle_dock(k: Kind, name: &str) { if widgets::on(k) { widgets::dock(k, !read_bool(name, false)); } else { flip(name, false); } }
fn destroy() { if let Some(h) = window() { unsafe { let _ = DestroyWindow(h); } } }

/// Faz o que o controle pede. true: era um ajuste guardado em Config (falta gravar e reler os atalhos).
fn perform(id: i32) -> bool {
    if id != SEARCH_BOX { with(|s| s.searching = false); } // clicar fora tira o foco da busca
    if key_index(id).is_none() { stop_capture(); } // clicar em outro lugar cancela a captura
    touch_preset(id);
    if let Some(d) = slider_for(id) { slider_put(d.id, slider_snap(&d, (slider_get(d.id) + if id == d.id { -d.step } else { d.step }) as f32)); return false; }
    let sync_clock = |f: fn(&mut clock::Opts)| { clock::update(f); clock::sync(); };
    let open = |what: &str| { win::open(what, ""); };
    match id {
        // ajustes de Config
        TOG_SPACE => config::update(|c| c.space = !c.space),
        TOG_ALT => config::update(|c| c.alt = !c.alt),
        DPI72 | DPI300 => config::update(|c| c.dpi300 = id == DPI300),
        PDF_SMALL | PDF_RAW => config::update(|c| c.pdf_raw = id == PDF_RAW),
        VEC_TEXT | VEC_CURVES => config::update(|c| c.vector_text_paths = id == VEC_CURVES),
        TOG_AUTO => { autostart::set(!autostart::enabled()); }
        TOG_PICKER => config::update(|c| c.picker = !c.picker),
        TOG_TEMP_DEL => config::update(|c| c.temp_permanent = !c.temp_permanent),
        TOG_UPDATE => config::update(|c| c.auto_update = !c.auto_update),
        TOG_REPORTS => { diag::set_consent(!diag::consent()); diag::log(if diag::consent() { "envio de relatórios: aceito" } else { "envio de relatórios: recusado" }); }
        ANIM0..=ANIM2 => { config::update(|c| c.anim_speed = (id - ANIM0) as u32); set_anim_speed(ANIM_RATE[(id - ANIM0) as usize]); }
        // relógio, foco e agenda
        CLOCK_ON => clock::enable(!clock::opts().time),
        CLOCK_FONT => {
            let o = clock::opts();
            if let Some(h) = window() { match clock::pick_font(h, &FontChoice { face: o.font, px: o.font_px, weight: 400, italic: false }) {
                Ok(Some(f)) => { clock::update(|o| (o.font, o.font_px) = (f.face, f.px)); clock::render(); }
                r => app::show(r.map(|_| ())),
            } }
        }
        POMO_T0..=POMO_T2 => clock::update(|o| o.pomo_times = (id - POMO_T0) as u32),
        POMO_C0..=POMO_C3 => { clock::update(|o| o.pomo_colors = (id - POMO_C0) as u32); clock::render(); }
        CLK100 | CLK90 | CLK70 => { clock::update(|o| o.scale_pct = [100, 90, 70][(id - CLK100) as usize]); clock::render(); }
        CLOCK_DOCK => clock::dock(!clock::opts().docked),
        OCR_ON => { clock::update(|o| o.ocr = !o.ocr); global_keys::register(); clock::render(); }
        OCR_KEEP | OCR_JOIN => { write_bool("OcrJoin", id == OCR_JOIN); }
        THEFT_ON => { if clock::theft_running() { app::show(clock::toggle_theft()); } sync_clock(|o| o.theft_on = !o.theft_on); }
        FOCO_ON => { if clock::pomodoro().is_some() { clock::pomodoro_stop(); } sync_clock(|o| o.pomo_on = !o.pomo_on); }
        AGENDA_ON => { clock::update(|o| o.agenda_on = !o.agenda_on); clock::render(); if clock::opts().agenda_on { gcal::now(); } }
        _ => { act_now(id, sync_clock, open); return false; }
    }
    true
}
/// Ações que já gravam o que precisam ou só abrem algo.
fn act_now(id: i32, sync_clock: impl Fn(fn(&mut clock::Opts)), open: impl Fn(&str)) {
    match id {
        HK_REST0..=HK_REST_LAST => { let i = (id - HK_REST0) as usize; if set_key(i, KEYS[i].def) { saved(t("Atalho restaurado", "Shortcut restored", "Atajo restaurado")); } } // tecla padrão em uso: a linha avisa
        WSEL0..=WSEL_LAST => with(|s| s.w_sel = Some((id - WSEL0) as usize)),
        WADD0..=WADD_LAST => { let i = (id - WADD0) as usize; with(|s| s.w_sel = Some(i)); if !widgets::on(Kind::ALL[i]) { toggle_widget(Kind::ALL[i]); } } // liga e já mostra os ajustes dele
        PRESET0..=PRESET2 => presets::apply([presets::Preset::Minimal, presets::Preset::Design, presets::Preset::Custom][(id - PRESET0) as usize]),
        NAV_TOGGLE => with(|s| (s.nav_mini, s.searching) = (!s.nav_mini, false)),
        SEARCH_BOX => with(|s| (s.nav_mini, s.searching, s.focus) = (false, true, 0)),
        KEYS_RESET => { // os atalhos globais voltam ao padrão do Vizu
            for k in &KEYS { write_dword(k.reg, k.def); }
            with(|s| s.refused = None);
            global_keys::register();
            saved(t("Atalhos restaurados", "Shortcuts restored", "Atajos restaurados"));
        }
        UNINST_NO => with(|s| s.ask(None)),
        NAV_BACK => step(-1),
        NAV_FWD => step(1),
        BTN_MAX => if let Some(h) = window() { unsafe { let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); } },
        BTN_RESET => with(|s| s.ask(Some(Ask::Reset))),
        RESET_YES => { // o Vizu reinicia: a instância nova apaga os ajustes e abre como recém-instalada
            with(|s| s.ask = None);
            if clock::opts().docked { clock::dock(false); } // devolve o relógio do Windows à barra
            tray::restart("/reset-settings /settings");
        }
        TOG_CHAT => sync_clock(|o| o.chat = !o.chat),
        CHAT_EDIT => edit_chat_button(),
        TOG_OCR_BTN => sync_clock(|o| o.ocr_btn = !o.ocr_btn),
        TOG_REC_BTN => sync_clock(|o| o.rec_btn = !o.rec_btn),
        TOG_CLOCK_CLEAN => sync_clock(|o| o.clean = !o.clean),
        HK_OCR | HK_CLEAN | HK_REC | HK_AGENDA..=HK_CLIP => capture(id),
        TOG_CLIP => { write_bool("ClipOn", !clipboard::on()); clipboard::sync(); clipboard::repaint(); }
        CLIP_OPEN => app::show(clipboard::open()),
        CLIP_APPS => edit_clip_apps(),
        GC_LINK => edit_google_link(),
        GC_NOW => gcal::refresh(),
        GC_OFF => app::show(gcal::forget()),
        REC_OPEN => app::show(record_ui::open_bar()),
        ADV0..=ADV5 => with(|s| { let a = &mut s.adv[(id - ADV0) as usize]; *a = !*a; }),
        LINK_ABOUT | LINK_THANKS | LINK_TERMS => go(with(|s| s.nav), match id { LINK_ABOUT => 1, LINK_THANKS => 2, _ => 3 }),
        BACK => { // de volta à página de onde veio, na mesma altura
            let (nav, prev) = with(|s| (s.nav, s.hist_at.checked_sub(1).and_then(|i| s.hist.get(i)).is_some_and(|e| e.nav == s.nav && e.page == 0)));
            if prev { step(-1); } else { go(nav, 0); }
        }
        BTN_UNINSTALL => with(|s| s.ask(Some(Ask::Uninstall))),
        UNINST_YES => { // o desinstalador pergunta antes e fecha o Vizu
            with(|s| s.ask = None);
            destroy();
            if let Ok(exe) = std::env::current_exe() { win::open(&exe.to_string_lossy(), "/uninstall"); }
        }
        BTN_LITE_UPGRADE => open("https://github.com/thiagohcrispim-web/vizu/releases/latest"),
        BTN_FOLDER => show_in_folder(),
        BTN_QUIT => { destroy(); tray::quit(); }
        NEON0..=NEON5 | NEON_RGB => {
            if cfg().theme_mode != ThemeMode::Crispy as u32 { return saved(t("Disponível no tema Crispy", "Available in the Crispy theme", "Disponible en el tema Crispy")); } // a escolha guardada continua
            let c = if id == NEON_RGB { pick_color(cfg().neon, &NEON_PRESETS) } else { Some(NEON_PRESETS[(id - NEON0) as usize]) };
            if let Some(v) = c { change(|c| c.neon = v); theme::apply(); }
        }
        THEFT_HIST => app::show(clock::open_theft_history()),
        STE => if let Some(h) = window() { hearts::start(h); },
        PRIMAO => app::show(game::start()), // segredo: sem destaque nenhum
        OCR_LANG => open("ms-settings:regionlanguage"),
        UI_FONT => if let Some(f) = pick_face(theme::font(), 400, false) {
            write_str("UiFont", if f.face == theme::default_font() { "" } else { &f.face });
            theme::load_font();
            theme::apply();
        },
        CL_OPEN => app::show(clean_ui::open()),
        AGE1 | AGE7 | AGE30 => { write_dword("CleanAgeDays", match id { AGE1 => 1, AGE7 => 7, _ => 30 }); }
        TOG_CLEAN_BIN => { flip("CleanRecycle", true); }
        TOG_DISK_W => toggle_widget(Kind::Disk),
        TOG_PERF_W => toggle_widget(Kind::Perf),
        TOG_AI_W => toggle_widget(Kind::Ai),
        TOG_BAT_W => toggle_widget(Kind::Bat),
        TOG_MUSIC_W => toggle_widget(Kind::Music),
        TOG_DISK_WARN => { flip("DiskWarn", true); widgets::render_all(); }
        DISK_ALL0 | DISK_ALL1 => {
            write_bool("DiskAll", id == DISK_ALL1); widgets::render_all();
            if read_dword("PerfWidgetX", 0x8000_0000) == 0x8000_0000 && widgets::on(Kind::Perf) { widgets::enable(Kind::Perf, false); widgets::enable(Kind::Perf, true); } // não arrastado: desce junto
        }
        TOG_BAT_DOCK => toggle_dock(Kind::Bat, "BatDocked"),
        TOG_MUSIC_DOCK => toggle_dock(Kind::Music, "MusicDocked"),
        TOG_MUSIC_COMPACT => { flip("MusicCompact", false); widgets::render_all(); }
        // ilha
        TOG_ISLE => { flip("Island", false); island::sync(); }
        ISLE_FORM0 | ISLE_FORM1 => { write_dword("IslandForm", (id - ISLE_FORM0) as u32); show_island(); }
        ISLE_EDGE0..=ISLE_EDGE3 => { island::save_place(Place { edge: [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right][(id - ISLE_EDGE0) as usize], pos: 500 }); show_island(); ai_notch::render(); }
        TOG_ISLE_HIDE => { write_bool("IslandHide", !island::hides()); show_island(); }
        ISLE_OPEN0 | ISLE_OPEN1 => { write_dword("IslandOpen", (id - ISLE_OPEN0) as u32); }
        TOG_ISLE_DROP => { write_bool("IslandDrop", !island_files::receives()); }
        TOG_ISLE_LIVE => { write_bool("IslandLive", !island::live()); island::sync(); }
        ISLE_MON0..=ISLE_MON3 => { island::toggle_monitor((id - ISLE_MON0) as usize); island::sync(); }
        ISLE_SPEED0..=ISLE_SPEED2 => { write_dword("IslandSpeed", (id - ISLE_SPEED0) as u32); island::apply_speed(); }
        ISLE_TAB0..=ISLE_TAB4 => { island_open::toggle_tab((id - ISLE_TAB0) as usize); island::render_all(); }
        ISLE_BLK0..=ISLE_BLK5 => { island_open::toggle_block((id - ISLE_BLK0) as usize); island::render_all(); }
        TOG_ISLE_CLAUDE => { // ligar mostra antes o que muda no settings.json; desligar tira só o trecho do Vizu
            if claude_ui::on() { saved(if claude_ui::undo().is_ok() { t("Removido do Claude Code", "Removed from Claude Code", "Quitado de Claude Code") } else { t("Não foi possível alterar o settings.json", "Couldn't change settings.json", "No se pudo cambiar settings.json") }); }
            else { match claude_ui::plan() {
                Ok(code) => with(|s| s.ask(Some(Ask::Claude(code)))),
                Err(e) => { diag::log(&format!("avisos do Claude Code: {e}")); saved(t("O settings.json tem um erro. Nada foi alterado", "settings.json has an error. Nothing was changed", "settings.json tiene un error. No se cambió nada")); }
            } }
        }
        CLAUDE_YES => {
            with(|s| s.ask(None));
            saved(match claude_ui::apply() {
                Ok(Applied::Ok) => t("Avisos do Claude Code ligados", "Claude Code alerts on", "Avisos de Claude Code activados"),
                Ok(Applied::Changed) => t("O arquivo mudou agora há pouco. Tente de novo", "The file just changed. Try again", "El archivo acaba de cambiar. Inténtalo de nuevo"),
                Err(_) => t("Não foi possível alterar o settings.json", "Couldn't change settings.json", "No se pudo cambiar settings.json"),
            });
        }
        // uso de IA
        AI_INSTALL => app::show(ai_notch::claude_install_and_login()),
        AI_EDGE0..=AI_EDGE3 => ai_notch::set_edge([1, 0, 2, 3][(id - AI_EDGE0) as usize]), // na tela: esquerda, direita, topo, base
        AI_RECENTER => ai_notch::recenter(),
        AI_SHOW_LEFT => { flip("AiShowLeft", false); ai_notch::apply(); }
        AI_LIM_RESET => { write_dword("AiWarn", 75); write_dword("AiCrit", 90); ai_notch::apply(); }
        AI_WEEK0..=AI_WEEK2 => { write_dword("AiWeekRing", (id - AI_WEEK0) as u32); ai_notch::apply(); }
        AI_SHOW0..=AI_SHOW2 => { write_dword("AiShow", (id - AI_SHOW0) as u32); ai_notch::apply(); }
        AI_SIZE0..=AI_SIZE2 => { write_dword("AiSize", (id - AI_SIZE0) as u32); ai_notch::apply(); }
        AI_HIDE_FULL => { flip("AiHideFull", true); ai_notch::apply(); }
        AI_NOTIFY => { flip("AiResetNotify", true); }
        AI_SOUND => { flip("AiResetSound", true); }
        AI_PREVIEW => ai_notch::toast_show(0, 0, true),
        // aparência e sistema
        THEME0..=THEME3 | THEME4 => {
            change(|c| c.theme_mode = if id == THEME4 { ThemeMode::Classic as u32 } else { (id - THEME0) as u32 });
            theme::apply();
            if let Some(h) = window() { enable_glass(h, app::theme().dark); }
        }
        TOG_TRAY => { change(|c| c.tray = !c.tray); tray::update(); }
        BTN_UPDATE => updater::check(true),
        BTN_FOLDERS => if let Some(f) = folders_file() { win::open("notepad.exe", &format!("\"{}\"", f.display())); },
        LANG_PT..=LANG_ES => { write_dword("Language", (id - LANG_PT + 1) as u32); i18n::load(); }
        TUT_OPEN => app::show(tutorial::open()),
        INSPECT => app::show(inspect::start()),
        BTN_CLOSE => close(),
        RING_RESET => { // apaga os 8 atalhos de programas do menu radial (pede confirmação)
            if message(t("Apagar os 8 atalhos de programas do menu radial?\nOs espaços voltam a mostrar \"Clique para definir o atalho\".", "Delete the 8 program shortcuts of the radial menu?\nThe slots go back to \"Click to set the shortcut\".",
                "¿Borrar los 8 accesos de programas del menú radial?\nLos espacios vuelven a mostrar \"Haz clic para definir el acceso\"."),
                t("Resetar atalhos do menu radial", "Reset radial menu shortcuts", "Restablecer accesos del menú radial"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES { for i in 0..RING_APPS { reg::delete(&ring_app(i)); } }
        }
        // WallEngine: chuva, olho, WallClock e calendário no fundo
        LIVE0..=LIVE2 => change_wall(|c| (c.rain_enabled, c.eye_on) = (id == LIVE1, id == LIVE2)),
        EYE_GRID0 | EYE_GRID1 => change_wall(|c| c.eye_grid = (id - EYE_GRID0) as u32),
        RAIN_COLOR0..=RAIN_COLOR4 => change_rain(|c| c.rain_color = RAIN_COLORS[(id - RAIN_COLOR0) as usize]),
        RAIN_COLOR_CUSTOM => if let Some(v) = pick_color(cfg().rain_color, &RAIN_COLORS[..1]) { change_rain(|c| c.rain_color = v); },
        RAIN_CHAR0..=RAIN_CHAR2 => change_rain(|c| c.rain_charset = (id - RAIN_CHAR0) as u32),
        RAIN_FPS0..=RAIN_FPS2 => change_rain(|c| c.rain_fps = [20, 24, 30][(id - RAIN_FPS0) as usize]),
        RAIN_CUSTOM_CHARS => { // como no C++: só mostra os caracteres atuais
            let text = format!("{}{}", t("Clique em \"OK\" para manter os caracteres atuais ou \"Cancelar\" para limpar.\nCaracteres atuais: ", "Click OK to keep current characters or Cancel to clear.\nCurrent: ", "Haz clic en OK para mantener los caracteres actuales o Cancelar para borrar.\nActuales: "), cfg().rain_custom_chars);
            message(&text, t("Caracteres personalizados", "Custom characters", "Caracteres personalizados"), MB_OKCANCEL);
        }
        WC_ON => change_wall(|c| c.wc_on = !c.wc_on),
        WC_GLASS => change_wall(|c| c.wc_glass = !c.wc_glass),
        WC_FONT => {
            let c = cfg();
            if let Some(f) = pick_face(if c.wc_font.is_empty() { theme::font() } else { c.wc_font.clone() }, c.wc_font_weight, c.wc_font_italic) { change_wall(|c| (c.wc_font, c.wc_font_weight, c.wc_font_italic) = (f.face, f.weight, f.italic)); }
        }
        WC_COL0..=WC_COL2 => { let i = (id - WC_COL0) as usize; if let Some(v) = pick_color(cfg().wc_color[i], &[]) { change_wall(|c| c.wc_color[i] = v); } }
        WC_COL_MINUS => if cfg().wc_count > 1 { change_wall(|c| c.wc_count -= 1); },
        WC_COL_PLUS => if cfg().wc_count < 3 { change_wall(|c| c.wc_count += 1); },
        CAL_ON => change_wall(|c| c.cal_on = !c.cal_on),
        CAL_BOX => if let Some(v) = pick_color(cfg().cal_box, &[]) { change(|c| c.cal_box = v); wallcal::render(); },
        CAL_NUM => if let Some(v) = pick_color(cfg().cal_num, &[]) { change(|c| c.cal_num = v); wallcal::render(); },
        CAL_RESET => { change(|c| (c.cal_box, c.cal_opacity, c.cal_num, c.cal_scale) = (0, 40, 0xFFFFFF, 100)); wallcal::place(); }
        _ => {}
    }
}
/// Ações que só navegam ou abrem algo não mostram o aviso "Salvo".
fn silent(id: i32) -> bool {
    key_index(id).is_some() || matches!(id, NAV0..=NAV_LAST | SEARCH0..=SEARCH_LAST | ADV0..=ADV5 | TIP0..=TIP_LAST | HK_REST0..=HK_REST_LAST | WSEL0..=WSEL_LAST
        | TOG_ISLE_CLAUDE | CLAUDE_YES | NAV_TOGGLE | SEARCH_BOX | KEYS_RESET | UNINST_YES | UNINST_NO | BTN_UNINSTALL | BTN_RESET | RESET_YES | NAV_BACK | NAV_FWD | BTN_MAX | LINK_ABOUT | LINK_THANKS | LINK_TERMS
        | BACK | BTN_CLOSE | TUT_OPEN | CL_OPEN | REC_OPEN | CLIP_OPEN | CLIP_APPS | GC_LINK | GC_NOW | GC_OFF | BTN_FOLDER | BTN_FOLDERS | BTN_QUIT | INSPECT | CHAT_EDIT | OCR_LANG | AI_PREVIEW | THEFT_HIST | BTN_UPDATE | BTN_LITE_UPGRADE | STE
        | PRIMAO | AI_INSTALL | UI_FONT | CLOCK_FONT | WC_FONT | WC_COL0..=WC_COL2 | CAL_BOX | CAL_NUM | NEON0..=NEON5 | NEON_RGB | RAIN_COLOR_CUSTOM | RAIN_CUSTOM_CHARS | RING_RESET | AI_RECENTER)
}
/// O clique (ou Enter) num controle.
pub fn run(mut id: i32) {
    if (SEARCH0..=SEARCH_LAST).contains(&id) { // resultado da busca: abre a página do ajuste
        let Some(&(page, widget)) = with(|s| s.found.get((id - SEARCH0) as usize).copied()).as_ref() else { return };
        if widget.is_some() { with(|s| s.w_sel = widget); } // ajuste de um widget: abre com o painel dele, mesmo desligado
        id = NAV0 + page;
    }
    if is_nav(id) { return go(id - NAV0, 0); }
    let crispy = (NEON0..=NEON5).contains(&id) && cfg().theme_mode == ThemeMode::Crispy as u32;
    if perform(id) { config::save(); hotkeys::update(); }
    if crispy { saved(t("Cor de destaque alterada", "Accent color changed", "Color de acento cambiado")); } else if !silent(id) { saved(t("Salvo", "Saved", "Guardado")); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vizu_core::testutil::IsolatedRegistry;
    #[test]
    fn textos_digitados() {
        assert_eq!(["", " \"chatgpt.com\" ", "mailto:a@b.c", r"C:\x.exe", "http://a", "spotify:x"].map(normalize_target), ["https://chatgpt.com", "https://chatgpt.com", "mailto:a@b.c", r"C:\x.exe", "http://a", "https://spotify:x"]);
        assert_eq!(parse_folders("\u{FEFF}Edit\r\n \\Links\\Fontes/ \n..\\x\na:b\n\n"), ["Edit", "Links\\Fontes"]);
        assert_eq!(parse_folders("?"), ["Edit", "Links", "Preview"]);
        assert!(join_apps(&"programa-comprido.exe;".repeat(40)).encode_utf16().count() < 250);
        assert_eq!(swap_rgb(swap_rgb(0x123456).0).0, 0x123456);
        let mut s = String::from("segredo"); wipe(&mut s); assert!(s.is_empty());
    }
    #[test]
    fn deslizantes_nos_limites() {
        let _r = IsolatedRegistry::new();
        for (id, lo, hi, step) in SLIDERS {
            let d = slider_for(id + 1).unwrap();
            assert_eq!((d.id, slider_snap(&d, 1e6)), (id, hi));
            assert!(slider_snap(&d, -1e6) >= lo && step > 0);
        }
        write_dword("AiWarn", 80);
        assert_eq!(slider_snap(&slider_for(AI_CRIT_MINUS).unwrap(), 10.0), 85); // sempre acima do de atenção
    }
    #[test]
    fn voltar_e_avancar() {
        let mut s = State::default();
        s.scroll = 30.0;
        s.go(PG_VER, 0); s.scroll = 70.0; s.go(PG_VER, 1);
        assert_eq!((s.hist.len(), s.can_step(1), s.can_step(-1)), (3, false, true));
        s.step_page(-1);
        assert_eq!((s.nav, s.page, s.scroll), (PG_VER, 0, 70.0));
        s.step_page(-1);
        assert_eq!((s.nav, s.scroll, s.can_step(-1), s.can_step(1)), (PG_GERAL, 30.0, false, true));
        s.query = "x".into(); // na busca, voltar só sai da busca
        s.step_page(-1);
        assert_eq!((s.nav, s.query.is_empty()), (PG_GERAL, true));
        s.go(PG_WALL, 0); // abrir outra página apaga o que estava à frente
        assert_eq!((s.hist.len(), s.can_step(1)), (2, false));
        s.focus = BTN_RESET; s.ask(Some(Ask::Reset));
        assert_eq!(s.focus, UNINST_NO);
        s.ask(None);
        assert_eq!(s.focus, BTN_RESET);
    }
    #[test]
    fn todo_controle_faz_algo() { // número novo sem ação passaria despercebido
        let ids: Vec<(&str, i32)> = include_str!("ids.rs").split("pub const ").skip(1).filter_map(|l| { let (n, v) = l.split_once(": i32 = ")?; Some((n, v.split(';').next()?.parse().ok()?)) }).collect();
        let word = |c: char| !(c.is_ascii_alphanumeric() || c == '_');
        let src = include_str!("actions.rs").split("#[cfg(test)]").next().unwrap();
        let mut done: Vec<i32> = src.split(word).filter_map(|w| ids.iter().find(|x| x.0 == w)).map(|x| x.1).collect();
        for w in src.split(|c: char| word(c) && c != '.' && c != '=').filter(|w| w.contains("..=")) {
            if let Some((a, b)) = w.split_once("..=") { if let (Some(a), Some(b)) = (ids.iter().find(|x| x.0 == a), ids.iter().find(|x| x.0 == b)) { done.extend(a.1..=b.1); } }
        }
        let missing: Vec<_> = ids.iter().filter(|x| !x.0.ends_with("_PLUS") && !done.contains(&x.1)).map(|x| x.0).collect();
        assert_eq!(missing, ["SYS_TOGGLE", "RAIN_ENABLED", "SEC_RAIN"]); // no C++ também não têm linha na tela
    }
}

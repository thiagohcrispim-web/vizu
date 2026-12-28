// pages.rs - o conteúdo de cada página: grupos e linhas, na ordem em que aparecem (PaintSettings do Vizu.cpp).
use super::{actions::*, view::*, *};
use crate::{ai_notch, autostart, claude_ui, clipboard, clock::{Opts, POMO_PAIRS}, gcal, global_keys::{self, Clash, KEYS}, island, island_files, island_open, theme, widgets::{self, Kind}};
use vizu_core::{config::{lite, Config}, diag, i18n::{self, t}, reg::{read_bool, read_dword, read_str}, tf, ui::*, vector_convert, VERSION};
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows_numerics::Vector2;

pub fn draw(v: &mut View, c: &Config, k: &Opts) {
    let pg = v.st.nav;
    let desc = [
        t("Como o Vizu começa, como ele se parece e quem ele é.", "How Vizu starts, how it looks and who it is.", "Cómo empieza Vizu, cómo se ve y quién es."),
        t("Veja qualquer arquivo sem abrir o programa.", "See any file without opening the program.", "Mira cualquier archivo sin abrir el programa."),
        t("Troque o formato de um arquivo em um gesto.", "Change a file's format in one gesture.", "Cambia el formato de un archivo en un gesto."),
        t("Hora e compromissos sempre à mão.", "Time and appointments always at hand.", "Hora y citas siempre a mano."),
        t("Informações sempre à vista.", "Information always in sight.", "Información siempre a la vista."),
        t("Hora, música, agenda e arquivos na borda da tela.", "Time, music, agenda and files at the screen edge.", "Hora, música, agenda y archivos en el borde de la pantalla."),
        t("Atalhos para o trabalho do dia a dia.", "Shortcuts for everyday work.", "Atajos para el trabajo diario."),
        t("Wallpaper animado, relógio e calendário no fundo da sua área de trabalho.", "Animated wallpaper, clock and calendar on your desktop background.", "Fondo animado, reloj y calendario en el fondo de tu escritorio."),
        t("Todos os atalhos em um só lugar. Clique e aperte as teclas.", "All shortcuts in one place. Click and press the keys.", "Todos los atajos en un solo lugar. Haz clic y pulsa las teclas.")
    ][pg as usize];
    v.page_header(ICO[pg as usize], page_name(pg), desc);
    let before = v.sec;
    let full = !lite(); // Lite: Geral, Visualizar, o OCR e Teclado
    match pg {
        PG_GERAL => { geral_inicio(v); geral(v, c); }
        PG_VER => visualizar(v, c),
        PG_CONV if full => converter(v, c),
        PG_RELOGIO if full => relogio(v, k),
        PG_WIDGETS if full => widgets_page(v),
        PG_ISLE if full => ilha(v),
        PG_FERR => { if full { limpeza_e_historico(v, c, k); } ferramentas(v, k); }
        PG_WALL if full => wall(v, c),
        PG_TECLADO => teclado(v, k),
        _ => {}
    }
    if v.sec == before { // página sem nada nesta edição
        let s = v.c.s;
        v.p.text(t("Disponível na edição completa do Vizu.", "Available in the full edition of Vizu.", "Disponible en la edición completa de Vizu."), rect(v.c.x0 + 8.0 * s, v.y, v.c.x0 + v.c.col_w, v.y + 24.0 * s), 14.0, v.th.text2, NORMAL, LEFT);
        v.y += 40.0 * s;
    }
}

/// Altura das linhas: todas têm 48 px.
fn rh(v: &View) -> f32 { 48.0 * v.c.s }
/// Atalho global: as próprias teclas são o botão.
fn hotkey_row<'r>(h: f32, id: i32) -> Row<'r> {
    row(h, move |v, r| {
        let Some(i) = key_index(id) else { return };
        let s = v.c.s;
        v.label(r, t("Atalho do teclado", "Keyboard shortcut", "Atajo de teclado"), if id != HK_OCR && id != HK_REC { t("Clique e aperte a combinação: Ctrl, Alt ou Win + tecla. Esc cancela e Backspace remove.", "Click and press the combination: Ctrl, Alt or Win + key. Esc cancels and Backspace removes it.", "Haz clic y pulsa la combinación: Ctrl, Alt o Win + tecla. Esc cancela y Retroceso la quita.") }
            else { t("Clique e aperte a combinação: Ctrl, Alt ou Win + tecla. Esc cancela e Backspace volta ao padrão.", "Click and press the combination: Ctrl, Alt or Win + key. Esc cancels and Backspace restores the default.", "Haz clic y pulsa la combinación: Ctrl, Alt o Win + tecla. Esc cancela y Retroceso restaura el estándar.") });
        v.ctl = v.hotkey_box(id, KEYS[i].get(), r.right - 16.0 * s, (r.top + r.bottom) / 2.0);
        if (v.refused(i).is_some() || global_keys::taken(i)) && v.st.cap != id {
            let e = t("Já está em uso", "Already in use", "Ya está en uso");
            let w = v.p.measure(e, 12.5, NORMAL) + 2.0 * s;
            v.p.text(e, rect(v.ctl - 10.0 * s - w, r.top, v.ctl - 10.0 * s, r.bottom), 12.5, v.c.danger, NORMAL, LEFT);
            v.ctl -= 10.0 * s + w;
        }
    })
}
/// Bolinha de cor clicável, com contorno.
fn color_dot(v: &mut View, cx: f32, cy: f32, id: i32, c: u32, rest: f32) {
    let s = v.c.s;
    let (dot, ring) = v.swatch(cx, cy);
    let hh = v.hit(id, ring);
    v.p.fill(dot, 11.0 * s, rgb(c));
    v.p.stroke(ring, 15.0 * s, rgba(0xFFFFFF, if hh { 0.6 } else { rest }), 1.4 * s);
}
/// Amostra de uma lista; a última é "RGB" (outra cor).
fn sample(v: &View, dot: Rect, ring: Rect, sel: bool, hh: bool, fill: Color, rgb_text: Option<Color>) {
    let s = v.c.s;
    v.p.fill(dot, 11.0 * s, fill);
    if let Some(c) = rgb_text { v.p.text("RGB", rect(dot.left - 6.0 * s, dot.top, dot.right + 6.0 * s, dot.bottom), 8.5, c, BOLD, CENTER); }
    if sel || hh { v.p.stroke(ring, 15.0 * s, if sel { v.th.text } else { v.th.text2 }, 1.4 * s); }
}

// ---------- Geral ----------
fn geral_inicio(v: &mut View) {
    let rh = rh(v);
    if !lite() {
        let rows = vec![row(rh, move |v, r| { v.label(r, t("Tutorial", "Tutorial", "Tutorial"), t("Veja em 1 minuto o que o Vizu faz.", "See in 1 minute what Vizu does.", "Mira en 1 minuto lo que hace Vizu."));
            v.pill(r, TUT_OPEN, t("Ver tutorial", "See tutorial", "Ver tutorial"), 1); })];
        v.section("", rows, false);
    }
    let rows = vec![
        row(rh, move |v, r| { v.label(r, t("Abrir com o Windows", "Open with Windows", "Abrir con Windows"), t("O Vizu fica pronto quando o PC liga.", "Vizu is ready when the PC starts.", "Vizu queda listo cuando el PC enciende.")); v.toggle(TOG_AUTO, r, autostart::enabled()); }),
        row(rh, move |v, r| { v.label(r, t("Pasta do programa", "Program folder", "Carpeta del programa"), ""); v.pill(r, BTN_FOLDER, t("Abrir", "Open", "Abrir"), 0); }),
        row(rh, move |v, r| { v.label(r, t("Fechar o Vizu", "Quit Vizu", "Cerrar Vizu"), t("Para tudo até você abrir de novo.", "Stops everything until you open it again.", "Detiene todo hasta que lo abras de nuevo.")); v.pill(r, BTN_QUIT, t("Fechar", "Quit", "Cerrar"), 0); }),
        row(rh, move |v, r| { v.label(r, t("Desinstalar o Vizu", "Uninstall Vizu", "Desinstalar Vizu"), t("Remove o programa e seus ajustes.", "Removes the program and its settings.", "Elimina el programa y sus ajustes."));
            v.pill(r, BTN_UNINSTALL, t("Desinstalar…", "Uninstall…", "Desinstalar…"), 2); }),
    ];
    v.section(t("Início", "Startup", "Inicio"), rows, false);
}
fn geral(v: &mut View, c: &Config) {
    let (rh, s, narrow) = (rh(v), v.c.s, v.c.narrow);
    // TEMAS: 5 cartões com miniatura
    let cols = if narrow { 3 } else { 5 };
    let temas = [(t("Claro", "Light", "Claro"), 0xFFFFFF, 0xE4E7EB, 0xFF6633, ThemeMode::Light), (t("Escuro", "Dark", "Oscuro"), 0x0B0B0C, 0x2A2A2E, 0xEDEDEF, ThemeMode::Dark),
        ("Windows", 0xE4E9F1, 0xFFFFFF, system_accent(), ThemeMode::Windows), ("Vizu Classic", 0x2E333B, 0x4A4F57, 0xFF6633, ThemeMode::Classic), ("Vizu Crispy", 0x070708, 0x1C1D22, neon_color(), ThemeMode::Crispy)];
    let id_of = |mode: u32| if mode == ThemeMode::Classic as u32 { THEME4 } else { THEME0 + mode as i32 };
    let mut rows = vec![row(if narrow { 250.0 } else { 134.0 } * s, move |v, r| {
        let gap = 12.0 * s;
        let cw = (r.right - r.left - 32.0 * s - (cols - 1) as f32 * gap) / cols as f32;
        (v.grp, v.grp_sel) = (THEME0, id_of(c.theme_mode));
        for (i, (name, bg, panel, acc, mode)) in temas.into_iter().enumerate() {
            let (cx, cy) = (r.left + 16.0 * s + (i % cols) as f32 * (cw + gap), r.top + 16.0 * s + (i / cols) as f32 * 116.0 * s);
            let (q, b) = (rect(cx, cy, cx + cw, cy + 102.0 * s), rect(cx + 4.0 * s, cy + 4.0 * s, cx + cw - 4.0 * s, cy + 66.0 * s));
            let (sel, hh) = (c.theme_mode == mode as u32, v.hit_r(id_of(mode as u32), q, q, 14.0 * s));
            v.p.thumb_card(q, b.bottom, name, sel, hh, v.c.card2);
            v.p.fill(b, 10.0 * s, rgb(bg));
            v.p.stroke(b, 10.0 * s, v.c.line, s);
            let bw = b.right - b.left;
            v.p.fill(rect(b.left + bw * 0.08, b.top + 11.0 * s, b.left + bw * 0.57, b.top + 18.0 * s), 3.5 * s, rgb(panel));
            v.p.fill(rect(b.left + bw * 0.08, b.top + 24.0 * s, b.left + bw * 0.40, b.top + 31.0 * s), 3.5 * s, rgb(panel));
            v.p.fill(rect(b.right - bw * 0.31, b.bottom - 20.0 * s, b.right - bw * 0.08, b.bottom - 9.0 * s), 5.5 * s, rgb(acc));
        }
        v.grp = 0;
    })];
    rows.push(dep(c.theme_mode == ThemeMode::Crispy as u32, row(rh, move |v, r| { // cor de destaque: amostras + RGB; só no Crispy
        v.label(r, t("Cor de destaque", "Accent color", "Color de acento"), t("Muda o neon de toda a interface. Disponível no tema Crispy.", "Changes the neon of the whole interface. Available in the Crispy theme.", "Cambia el neón de toda la interfaz. Disponible en el tema Crispy."));
        let b = v.rbox(r, 214.0 * s, 30.0);
        let cy = (b.top + b.bottom) / 2.0;
        let chosen = NEON_PRESETS.iter().position(|x| *x == c.neon);
        (v.grp, v.grp_sel) = (NEON0, chosen.map_or(NEON_RGB, |i| NEON0 + i as i32));
        for i in 0..7 {
            let (dot, ring) = v.swatch(b.left + 17.0 * s + i as f32 * 30.0 * s, cy);
            let (id, sel) = if i < 6 { (NEON0 + i as i32, chosen == Some(i)) } else { (NEON_RGB, chosen.is_none()) };
            let hh = v.hit_r(id, rect(ring.left, dot.top - 9.0 * s, ring.right, dot.bottom + 9.0 * s), dot, 11.0 * s);
            if i < 6 { sample(v, dot, ring, sel, hh, rgb(NEON_PRESETS[i]), None); }
            else { sample(v, dot, ring, sel, hh, if sel { rgb(c.neon) } else { v.c.line }, Some(if sel { rgb(0x0B0B0C) } else { v.th.text })); }
        }
        v.grp = 0;
    })));
    let still = reduced_motion();
    rows.push(dep(!still, row(rh, move |v, r| {
        v.label(r, t("Velocidade da animação", "Animation speed", "Velocidad de la animación"), if still { t("O Windows está com as animações desligadas, e o Vizu respeita.", "Animations are off in Windows, and Vizu follows that.", "Windows tiene las animaciones desactivadas, y Vizu lo respeta.") }
            else { t("Vale para as janelas, a ilha, os avisos e o menu do Alt.", "Applies to windows, the island, notices and the Alt menu.", "Vale para las ventanas, la isla, los avisos y el menú de Alt.") });
        v.seg(r, &[t("Lenta", "Slow", "Lenta"), "Normal", t("Rápida", "Fast", "Rápida")], c.anim_speed as usize, ANIM0);
    })));
    v.section(t("Aparência", "Appearance", "Apariencia"), rows, false);
    // SOBRE: versão, Sobre o programa e Agradecimentos
    let rows = vec![
        row(rh, move |v, r| { v.label(r, &format!("Vizu {}{}", short_version(), if lite() { " Lite" } else { "" }), t("Procura versões novas no GitHub.", "Looks for new versions on GitHub.", "Busca versiones nuevas en GitHub.")); v.pill(r, BTN_UPDATE, t("Procurar atualizações", "Check for updates", "Buscar actualizaciones"), 0); }),
        row(rh, move |v, r| { v.label(r, t("Sobre o programa", "About", "Acerca del programa"), ""); v.pill(r, LINK_ABOUT, t("Ver", "View", "Ver"), 0); }),
        row(rh, move |v, r| { v.label(r, t("Agradecimentos", "Thanks", "Agradecimientos"), ""); v.pill(r, LINK_THANKS, t("Ver", "View", "Ver"), 0); }),
    ];
    v.section(t("Sobre", "About", "Acerca de"), rows, false);
    // SISTEMA: Redefinir ajustes e Avançado
    let mut rows = vec![row(rh, move |v, r| { v.label(r, t("Redefinir ajustes", "Reset settings", "Restablecer ajustes"), t("Volta tudo ao padrão do Vizu. Pede confirmação antes.", "Returns everything to Vizu's defaults. Asks for confirmation first.", "Vuelve todo al estándar de Vizu. Pide confirmación antes."));
        v.pill(r, BTN_RESET, t("Redefinir…", "Reset…", "Restablecer…"), 2); })];
    v.advanced(&mut rows, SEC_SYS, vec![
        row(rh, move |v, r| { v.label(r, t("Fonte da interface", "Interface font", "Fuente de la interfaz"), t("Qualquer fonte instalada no Windows", "Any font installed in Windows", "Cualquier fuente instalada en Windows")); v.pill(r, UI_FONT, &theme::font(), 0); }),
        row(rh, move |v, r| { v.label(r, t("Ícone na área de notificação", "Notification area icon", "Icono en el área de notificación"), t("Reiniciar ou encerrar com um clique", "Restart or quit in one click", "Reiniciar o salir con un clic")); v.toggle(TOG_TRAY, r, c.tray); }),
        row(rh, move |v, r| {
            let set = (0..RING_APPS).filter(|i| !read_str(&ring_app(*i), "").is_empty()).count();
            let sub = tf!(("Programas do Alt sem nada selecionado · {} de {} definidos", "Programs on Alt with nothing selected · {} of {} set", "Programas del Alt sin nada seleccionado · {} de {} definidos"), set, RING_APPS);
            v.label(r, t("Resetar atalhos do menu radial", "Reset radial menu shortcuts", "Restablecer accesos del menú radial"), &sub);
            v.pill(r, RING_RESET, t("Resetar", "Reset", "Restablecer"), 0); }),
        row(rh, move |v, r| {
            v.label(r, t("Inspeção do Vizu", "Vizu inspection", "Inspección de Vizu"), t("Testa o Espaço, o Alt e as miniaturas e prepara um relatório para o suporte", "Tests Space, Alt and thumbnails and prepares a report for support", "Prueba Espacio, Alt y miniaturas y prepara un informe para soporte"));
            v.pill(r, INSPECT, t("Rodar inspeção", "Run inspection", "Ejecutar inspección"), 0); }),
        row(rh, move |v, r| { v.label(r, t("Idioma", "Language", "Idioma"), ""); v.seg(r, &["Português", "English", "Español"], i18n::current() as usize, LANG_PT); }),
        row(rh, move |v, r| {
            let ver = format!("{}{VERSION}", t("Versão ", "Version ", "Versión "));
            v.label(r, t("Atualizar automaticamente", "Update automatically", "Actualizar automáticamente"), &ver); v.toggle(TOG_UPDATE, r, c.auto_update); }),
        row(rh, move |v, r| {
            v.label(r, t("Enviar relatórios de erro anônimos", "Send anonymous error reports", "Enviar informes de error anónimos"), t("Versão, Windows, tema e onde deu erro. Nunca arquivos, pastas ou nomes.", "Version, Windows, theme and where it failed. Never files, folders or names.", "Versión, Windows, tema y dónde falló. Nunca archivos, carpetas ni nombres."));
            v.toggle(TOG_REPORTS, r, diag::consent()); }),
        row(rh, move |v, r| {
            v.label(r, t("Termos de uso e privacidade", "Terms of use and privacy", "Términos de uso y privacidad"), t("O que você aceita ao instalar e o que o Vizu envia", "What you accept when installing and what Vizu sends", "Lo que aceptas al instalar y lo que envía Vizu"));
            v.pill(r, LINK_TERMS, t("Ler", "Read", "Leer"), 0); }),
    ]);
    v.section(t("Sistema", "System", "Sistema"), rows, false);
    if lite() { // quadro do Lite: o que fica de fora e como conseguir
        let (y, x0, w, th) = (v.y, v.c.x0, v.c.col_w, v.th);
        let b = t("Para converter, relógio, agenda e Limpeza, rode o instalador e escolha Vizu ou Ultra.", "For converting, clock, agenda and Cleanup, run the installer and choose Vizu or Ultra.",
            "Para convertir, reloj, agenda y Limpieza, ejecuta el instalador y elige Vizu o Ultra.");
        let tw = w - 200.0 * s;
        let bh = v.para(b, 0.0, 0.0, tw, 12.5, th.text2, false, 1.36);
        let q = rect(x0, y, x0 + w, y + 54.0 * s + bh);
        v.card(q, 16.0 * s, 0x1FFF);
        v.p.text(t("O Lite mostra prévias e miniaturas.", "Lite shows previews and thumbnails.", "Lite muestra vistas previas y miniaturas."), rect(x0 + 16.0 * s, y + 14.0 * s, x0 + 16.0 * s + tw, y + 34.0 * s), 14.0, th.text, MEDIUM, LEFT);
        v.para(b, x0 + 16.0 * s, y + 38.0 * s, tw, 12.5, th.text2, true, 1.36);
        v.button(q.right - 16.0 * s, (q.top + q.bottom) / 2.0, BTN_LITE_UPGRADE, t("Atualizar edição", "Upgrade edition", "Mejorar edición"), 1, 170.0 * s);
        v.y = q.bottom + 26.0 * s;
    }
}
fn short_version() -> &'static str { if VERSION.matches('.').count() == 2 { VERSION.strip_suffix(".0").unwrap_or(VERSION) } else { VERSION } } // "9.12.0" -> "9.12"

fn visualizar(v: &mut View, c: &Config) {
    let rh = rh(v);
    let rows = vec![
        row(rh, move |v, r| { v.label(r, t("Visualizar pressionando a BARRA DE ESPAÇO", "Preview by pressing the SPACE BAR", "Ver pulsando la BARRA ESPACIADORA"), t("Selecione um arquivo e aperte Espaço", "Select a file and press Space", "Selecciona un archivo y pulsa Espacio")); v.toggle(TOG_SPACE, r, c.space); }),
        row(rh, move |v, r| { v.label(r, t("Ativar Conta-gotas", "Enable color picker", "Activar cuentagotas"), t("HEX, CMYK e PANTONE sugeridos; clique copia o HEX", "HEX, CMYK and suggested PANTONE; click copies the HEX", "HEX, CMYK y PANTONE sugeridos; clic copia el HEX")); v.toggle(TOG_PICKER, r, c.picker); }),
    ];
    v.section("", rows, false);
}
fn converter(v: &mut View, c: &Config) {
    let rh = rh(v);
    let mut rows = vec![row(rh, move |v, r| { v.label(r, t("Pressione ALT para converter o arquivo", "Press ALT to convert the file", "Pulsa ALT para convertir el archivo"), t("Roda do mouse ou clique no centro troca de lado", "Mouse wheel or center click flips sides", "Rueda del ratón o clic al centro cambia de lado")); v.toggle(TOG_ALT, r, c.alt); })];
    let mut adv = vec![
        row(rh, move |v, r| { v.label(r, t("Tempo segurando", "Hold time", "Tiempo manteniendo"), t("Quanto tempo Alt precisa ficar pressionado", "How long Alt must be held", "Cuánto tiempo hay que mantener Alt")); v.step(r, DELAY_MINUS, " ms"); }),
        row(rh, move |v, r| { v.label(r, t("Resolução", "Resolution", "Resolución"), t("Para os formatos de imagem", "For image formats", "Para los formatos de imagen")); v.seg(r, &["72 dpi", "300 dpi"], c.dpi300 as usize, DPI72); }),
        row(rh, move |v, r| { v.label(r, "PDF", t("Compacto ou sem compressão", "Compressed or uncompressed", "Comprimido o sin compresión")); v.seg(r, &[t("Compactado", "Compressed", "Comprimido"), t("Sem compressão", "Uncompressed", "Sin compresión")], c.pdf_raw as usize, PDF_SMALL); }),
        row(rh, move |v, r| { v.label(r, t("Qualidade JPG e PDF", "JPG and PDF quality", "Calidad JPG y PDF"), ""); v.step(r, QUAL_MINUS, "%"); }),
        row(rh, move |v, r| { v.label(r, t("Qualidade WEBP", "WEBP quality", "Calidad WEBP"), t("Menor = arquivo menor (75 é o ponto ideal)", "Lower = smaller file (75 is the sweet spot)", "Menor = archivo más pequeño (75 es lo ideal)")); v.step(r, WEBP_MINUS, "%"); }),
    ];
    if vector_convert::available() { adv.insert(3, row(rh, move |v, r| { v.label(r, t("Texto em SVG e EPS", "Text in SVG and EPS", "Texto en SVG y EPS"), t("Texto editável ou convertido em curvas", "Editable text or converted to outlines", "Texto editable o convertido en curvas")); v.seg(r, &[t("Editável", "Editable", "Editable"), t("Em curvas", "As paths", "En curvas")], c.vector_text_paths as usize, VEC_TEXT); })); }
    v.advanced(&mut rows, SEC_CONV, adv);
    v.section("", rows, false);
}

fn relogio(v: &mut View, k: &Opts) {
    let rh = rh(v);
    let mut rows = vec![
        row(rh, move |v, r| { v.label(r, t("Ativar Mini-relógio flutuante", "Enable floating mini clock", "Activar mini reloj flotante"), t("Mostra hora e data no fundo do Windows", "Shows time and date on the Windows desktop", "Muestra hora y fecha en el escritorio de Windows")); v.toggle(CLOCK_ON, r, k.time); }),
        row(rh, move |v, r| { v.label(r, t("Ativar Agenda", "Enable Agenda", "Activar Agenda"), t("Mostra seus próximos compromissos", "Shows your upcoming appointments", "Muestra tus próximos compromisos")); v.toggle(AGENDA_ON, r, k.agenda_on); }),
    ];
    if k.agenda_on {
        let gc = gcal::status();
        let on = !gc.is_empty();
        rows.push(row(rh, move |v, r| { v.label(r, t("Google Agenda", "Google Calendar", "Google Calendar"), t("Mostra os compromissos do Google, só leitura, com aviso 10 e 5 minutos antes. O link vale como senha: fica cifrado neste PC.", "Shows your Google events, read only, with reminders 10 and 5 minutes before. The link works like a password: it stays encrypted on this PC.", "Muestra tus eventos de Google, solo lectura, con aviso 10 y 5 minutos antes. El enlace vale como contraseña: queda cifrado en este PC."));
            v.pill(r, GC_LINK, if on { t("Trocar link", "Change link", "Cambiar enlace") } else { t("Conectar", "Connect", "Conectar") }, 0); }));
        if on {
            rows.push(row(rh, move |v, r| { v.label(r, &gc, t("Atualiza sozinho a cada 15 minutos. O Google pode levar algumas horas para pôr uma mudança neste link.", "Updates by itself every 15 minutes. Google may take a few hours to put a change in this link.", "Se actualiza solo cada 15 minutos. Google puede tardar unas horas en poner un cambio en este enlace.")); v.pill(r, GC_NOW, t("Atualizar", "Update", "Actualizar"), 0); }));
            rows.push(row(rh, move |v, r| { v.label(r, t("Desconectar do Google", "Disconnect from Google", "Desconectar de Google"), t("Apaga o link e a cópia deste PC. Nada muda no Google.", "Deletes the link and the copy from this PC. Nothing changes in Google.", "Borra el enlace y la copia de este PC. Nada cambia en Google.")); v.pill(r, GC_OFF, t("Desconectar", "Disconnect", "Desconectar"), 0); }));
        }
    }
    let mut adv = vec![];
    adv.push(row(rh, move |v, r| { v.label(r, t("Tamanho do relógio", "Clock size", "Tamaño del reloj"), ""); v.seg(r, &["100%", "90%", "70%"], if k.scale_pct == 90 { 1 } else if k.scale_pct == 70 { 2 } else { 0 }, CLK100); }));
    adv.push(row(rh, move |v, r| { v.label(r, t("Fonte do relógio", "Clock font", "Fuente del reloj"), t("Qualquer fonte instalada no Windows", "Any font installed in Windows", "Cualquier fuente instalada en Windows")); v.pill(r, CLOCK_FONT, &format!("{} · {} px", k.font, k.font_px), 0); }));
    adv.push(row(rh, move |v, r| { v.label(r, t("Anexar à barra de tarefas", "Attach to the taskbar", "Anclar a la barra de tareas"), t("O relógio do Windows some enquanto estiver anexado", "The Windows clock hides while attached", "El reloj de Windows se oculta mientras esté anclado")); v.toggle(CLOCK_DOCK, r, k.docked); }));
    adv.push(row(rh, move |v, r| { v.label(r, t("Ativar Roubo de tempo", "Enable Time theft", "Activar Robo de tiempo"), t("Caveira: conta quem te interrompeu", "Skull: counts who interrupted you", "Calavera: cuenta quién te interrumpió")); v.toggle(THEFT_ON, r, k.theft_on); }));
    if k.theft_on {
        adv.push(sub(row(rh, move |v, r| { v.label(r, t("Histórico", "History", "Historial"), t("Hoje e últimos 7 dias", "Today and last 7 days", "Hoy y últimos 7 días")); v.pill(r, THEFT_HIST, t("Abrir", "Open", "Abrir"), 0); })));
    }
    adv.push(row(rh, move |v, r| { v.label(r, t("Ativar Foco · Pomodoro", "Enable Focus · Pomodoro", "Activar Enfoque · Pomodoro"), t("Foco e pausa por cores", "Focus and break by color", "Enfoque y pausa por colores")); v.toggle(FOCO_ON, r, k.pomo_on); }));
    if k.pomo_on {
        adv.push(sub(row(rh, move |v, r| { v.label(r, t("Tempos", "Times", "Tiempos"), t("Foco · pausa · pausa longa, em minutos", "Focus · break · long break, in minutes", "Enfoque · pausa · pausa larga, en minutos")); v.seg(r, &["25 · 5 · 15", "50 · 10 · 20", "15 · 3 · 10"], k.pomo_times as usize, POMO_T0); })));
        adv.push(sub(row(rh, move |v, r| {
            v.label(r, t("Cores do Pomodoro", "Pomodoro colors", "Colores del Pomodoro"), t("Foco / pausa", "Focus / break", "Enfoque / pausa"));
            let (s, b) = (v.c.s, v.rbox(r, 150.0 * v.c.s, 30.0));
            let cy = (b.top + b.bottom) / 2.0;
            (v.grp, v.grp_sel) = (POMO_C0, POMO_C0 + k.pomo_colors as i32);
            for (i, [focus, rest]) in POMO_PAIRS.into_iter().enumerate() {
                let px = b.left + i as f32 * 50.0 * s + 6.0 * s;
                let all = rect(px - 4.0 * s, cy - 15.0 * s, px + 42.0 * s, cy + 15.0 * s);
                let (hh, sel) = (v.hit(POMO_C0 + i as i32, all), k.pomo_colors as usize == i);
                v.p.fill(rect(px, cy - 11.0 * s, px + 38.0 * s, cy + 11.0 * s), 11.0 * s, rgb(rest));
                v.p.fill(rect(px, cy - 11.0 * s, px + 27.0 * s, cy + 11.0 * s), 11.0 * s, rgb(focus));
                v.p.fill(rect(px + 19.0 * s, cy - 11.0 * s, px + 27.0 * s, cy + 11.0 * s), 0.0, rgb(rest));
                if sel || hh { v.p.stroke(all, 15.0 * s, if sel { v.th.text } else { v.th.text2 }, 1.4 * s); }
            }
            v.grp = 0;
        })));
    }
    v.advanced(&mut rows, SEC_TIME, adv);
    v.section("", rows, false);
}

// ---------- Ferramentas ----------
fn limpeza_e_historico(v: &mut View, c: &Config, k: &Opts) {
    let rh = rh(v);
    let mut rows = vec![
        row(rh, move |v, r| { v.label(r, t("Abrir a Limpeza", "Open Cleanup", "Abrir Limpieza"), t("Também no botão direito do fundo da pasta e na bandeja", "Also from a folder's background right-click and the tray", "También con clic derecho en el fondo de la carpeta y en la bandeja")); v.pill(r, CL_OPEN, t("Abrir", "Open", "Abrir"), 0); }),
        row(rh, move |v, r| { v.label(r, t("Ativar botão no box", "Enable button in the box", "Activar botón en la caja"), t("A vassoura antes do OCR abre a Limpeza", "The broom before OCR opens Cleanup", "La escoba antes del OCR abre Limpieza")); v.toggle(TOG_CLOCK_CLEAN, r, k.clean); }),
        hotkey_row(rh, HK_CLEAN),
    ];
    let mut adv = vec![];
    adv.push(row(rh, move |v, r| { v.label(r, t("Excluir direto", "Delete directly", "Eliminar directamente"), t("Revisar também sai de vez, sem passar pela Lixeira", "Review items also skip the Recycle Bin", "Revisar también se elimina sin pasar por la Papelera")); v.toggle(TOG_TEMP_DEL, r, c.temp_permanent); }));
    adv.push(row(rh, move |v, r| {
        v.label(r, t("Idade dos temporários", "Temp file age", "Antigüedad de temporales"), t("Só sai o que não foi mexido há mais tempo que isso", "Only files untouched for longer than this go", "Solo sale lo que no se tocó en más tiempo que esto"));
        v.seg(r, &[t("1 dia", "1 day", "1 día"), t("7 dias", "7 days", "7 días"), t("30 dias", "30 days", "30 días")], match read_dword("CleanAgeDays", 1) { 7 => 1, 30 => 2, _ => 0 }, AGE1);
    }));
    adv.push(row(rh, move |v, r| { v.label(r, t("Lixeira", "Recycle Bin", "Papelera"), t("Incluir a Lixeira na análise", "Include the Recycle Bin in the scan", "Incluir la Papelera en el análisis")); v.toggle(TOG_CLEAN_BIN, r, read_bool("CleanRecycle", true)); }));
    v.advanced(&mut rows, SEC_CLEAN, adv);
    v.section(t("Limpeza do PC", "PC cleanup", "Limpieza del PC"), rows, false);
    let clip_on = clipboard::on(); // Área de transferência
    let ignored = read_str("ClipIgnore", "");
    let mut ignored_tip = t("Sempre de fora: KeePass, KeePassXC, 1Password e Bitwarden", "Always left out: KeePass, KeePassXC, 1Password and Bitwarden", "Siempre fuera: KeePass, KeePassXC, 1Password y Bitwarden").to_string();
    if !ignored.is_empty() { ignored_tip += "; "; ignored_tip += &ignored; }
    let rows = vec![
        row(rh, move |v, r| { v.label(r, t("Guardar o que eu copiar", "Save what I copy", "Guardar lo que copio"), t("Até 200 textos, links, cores, imagens e arquivos, cifrados e só neste PC. Senhas marcadas pelo programa de origem não entram. Desligar não apaga o que já foi guardado.", "Up to 200 texts, links, colors, images and files, encrypted and only on this PC. Passwords flagged by the source program are skipped. Turning it off keeps what was already saved.", "Hasta 200 textos, enlaces, colores, imágenes y archivos, cifrados y solo en este PC. Las contraseñas marcadas por el programa de origen no entran. Apagarlo no borra lo ya guardado.")); v.toggle(TOG_CLIP, r, clip_on); }),
        row(rh, move |v, r| { v.label(r, t("Abrir o histórico", "Open the history", "Abrir el historial"), t("Buscar, copiar de novo, fixar e apagar", "Search, copy again, pin and delete", "Buscar, copiar de nuevo, fijar y borrar")); v.pill(r, CLIP_OPEN, t("Abrir", "Open", "Abrir"), 0); }),
        hotkey_row(rh, HK_CLIP),
        row(rh, move |v, r| { v.label(r, t("Programas ignorados", "Ignored programs", "Programas ignorados"), &ignored_tip); v.pill(r, CLIP_APPS, t("Editar", "Edit", "Editar"), 0); }),
    ];
    v.section(t("Área de transferência", "Clipboard", "Portapapeles"), rows, false);
}
/// OCR (também no Lite), Gravar tela e botão personalizado.
fn ferramentas(v: &mut View, k: &Opts) {
    let rh = rh(v);
    let mut ocr_sub = t("Lê o texto de qualquer área da tela", "Reads text from any area of the screen", "Lee el texto de cualquier área de la pantalla").to_string();
    let key = global_keys::name(KEYS[1].get());
    if !key.is_empty() { ocr_sub += " · "; ocr_sub += &key; }
    let mut rows = vec![row(rh, move |v, r| { v.label(r, "OCR", &ocr_sub); v.toggle(OCR_ON, r, k.ocr); })];
    if !lite() { rows.push(row(rh, move |v, r| { v.label(r, t("Ativar botão no box", "Enable button in the box", "Activar botón en la caja"), t("O botão de ler texto no relógio abre o OCR", "The read-text button on the clock opens OCR", "El botón de leer texto en el reloj abre el OCR")); v.toggle(TOG_OCR_BTN, r, k.ocr_btn); })); }
    rows.push(hotkey_row(rh, HK_OCR));
    if !lite() {
        rows.push(row(rh, move |v, r| { v.label(r, t("Gravar tela", "Record screen", "Grabar pantalla"), t("Vídeo MP4 com som do computador e microfone, salvo na pasta Vídeos", "MP4 video with computer sound and microphone, saved to Videos", "Video MP4 con sonido del equipo y micrófono, guardado en Videos")); v.pill(r, REC_OPEN, t("Abrir", "Open", "Abrir"), 0); }));
        rows.push(row(rh, move |v, r| { v.label(r, t("Ativar botão no box", "Enable button in the box", "Activar botón en la caja"), t("A bolinha vermelha no relógio abre a barra de gravação", "The red dot on the clock opens the recording bar", "El punto rojo del reloj abre la barra de grabación")); v.toggle(TOG_REC_BTN, r, k.rec_btn); }));
        rows.push(hotkey_row(rh, HK_REC));
        let chat_sub = if k.app == "https://chatgpt.com" { t("Abre o ChatGPT no relógio", "Opens ChatGPT from the clock", "Abre ChatGPT desde el reloj").into() } else { tf!(("Abre {}", "Opens {}", "Abre {}"), k.app) }; // o que o botão abre hoje
        rows.push(row(rh, move |v, r| { v.label(r, t("Botão do ChatGPT", "ChatGPT button", "Botón de ChatGPT"), &chat_sub); v.toggle(TOG_CHAT, r, k.chat); }));
        rows.push(row(rh, move |v, r| { v.label(r, t("Endereço do botão", "Button address", "Dirección del botón"), t("Troque o ChatGPT por outro site ou programa", "Swap ChatGPT for another site or program", "Cambia ChatGPT por otro sitio o programa")); v.pill(r, CHAT_EDIT, t("Editar botão", "Edit button", "Editar botón"), 0); }));
    }
    let mut adv = vec![];
    adv.push(row(rh, move |v, r| { v.label(r, t("Quebras de linha", "Line breaks", "Saltos de línea"), t("Ao copiar o texto lido", "When copying the text", "Al copiar el texto")); v.seg(r, &[t("Manter", "Keep", "Mantener"), t("Juntar", "Join", "Unir")], read_bool("OcrJoin", true) as usize, OCR_KEEP); }));
    let langs = v.st.langs.clone().unwrap_or_default();
    adv.push(row(rh, move |v, r| {
        let sub = format!("{}{langs}", t("Instalados: ", "Installed: ", "Instalados: "));
        v.label(r, t("Idiomas de leitura", "Reading languages", "Idiomas de lectura"), &sub); v.pill(r, OCR_LANG, t("Adicionar idioma…", "Add language…", "Añadir idioma…"), 0); }));
    if !lite() {
        let names = folder_names().join(", ") + t(" · cada uma com _Morto", " · each with _Morto", " · cada una con _Morto");
        adv.push(row(rh, move |v, r| { v.label(r, t("Pastas padrão Vizu", "Vizu folder set", "Carpetas estándar Vizu"), &names); v.pill(r, BTN_FOLDERS, t("Editar", "Edit", "Editar"), 0); }));
    }
    v.advanced(&mut rows, SEC_OTHER, adv);
    v.section(t("Ler texto, gravar e botão", "Read text, record and button", "Leer texto, grabar y botón"), rows, false);
}

// ---------- Widgets: miniaturas dos ligados, ajustes do escolhido e os desligados para adicionar ----------
/// Na ordem de Kind::ALL: controle que liga, nome e descrição.
fn widget_texts() -> [(i32, &'static str, &'static str); 5] {
    [(TOG_DISK_W, t("Espaço em disco", "Disk space", "Espacio en disco"), t("Espaço livre sempre visível na área de trabalho", "Free space always visible on the desktop", "Espacio libre siempre visible en el escritorio")),
        (TOG_PERF_W, t("Desempenho", "Performance", "Rendimiento"), t("Mostra se o PC está lento e o que está pesando", "Shows whether your PC is slow and what's heavy", "Muestra si el PC está lento y qué pesa")),
        (TOG_AI_W, t("Uso de IA", "AI usage", "Uso de IA"), t("Limites do Claude e do ChatGPT, preso na borda da tela", "Claude and ChatGPT limits, docked to the screen edge", "Límites de Claude y ChatGPT, en el borde de la pantalla")),
        (TOG_BAT_W, t("Bateria", "Battery", "Batería"), t("Bateria dos fones, mouses e teclados sem fio", "Battery of wireless headphones, mice and keyboards", "Batería de auriculares, ratones y teclados inalámbricos")),
        (TOG_MUSIC_W, t("Música", "Music", "Música"), t("Mostra e controla o que está tocando no Spotify, YouTube e outros", "Shows and controls what's playing on Spotify, YouTube and others", "Muestra y controla lo que suena en Spotify, YouTube y otros"))]
}
/// Formas simples numa cor só, com as cores do tema; o detalhe acende com o destaque quando ligado.
fn widget_thumb(v: &View, i: usize, f: Rect, on: bool) {
    let (s, th) = (v.c.s, v.th);
    v.p.fill(f, 10.0 * s, v.c.field); if v.c.claro { v.p.stroke(f, 10.0 * s, v.c.line, s); }
    let ink = |a| fade(th.text, a);
    let lit = if on { v.c.acc } else { ink(0.6) };
    let ox = if i == 2 { f.left } else { (f.left + f.right) / 2.0 - if i < 2 { 100.0 } else { 66.0 } * s }; // o trilho de IA fica junto da borda (à esquerda: o "i" ocupa o canto direito)
    let oy = f.top;
    let block = |x: f32, y: f32, w: f32, h: f32, rad: f32, c| v.p.fill(rect(ox + x * s, oy + y * s, ox + (x + w) * s, oy + (y + h) * s), rad * s, c);
    let path = |d: &str, x: f32, y: f32, c, st| v.p.feather(d, rect(ox + x * s, oy + y * s, ox + (x + 24.0) * s, oy + (y + 24.0) * s), 24.0 * s, c, st);
    match i {
        0 => { block(44.0, 20.0, 112.0, 44.0, 10.0, ink(0.10)); block(56.0, 31.0, 40.0, 5.0, 2.5, ink(0.75)); block(56.0, 49.0, 88.0, 5.0, 2.5, ink(0.30)); block(56.0, 49.0, 58.0, 5.0, 2.5, lit); }
        1 => { block(44.0, 14.0, 112.0, 56.0, 10.0, ink(0.10)); path("M56 50h16l7-22 11 30 8-18 6 10h40", 0.0, 0.0, lit, 2.5); }
        2 => {
            block(6.0, 8.0, 30.0, 68.0, 12.0, ink(0.10));
            for (y, arc) in [(17.0, "M12 4A8 8 0 1 1 6.65 17.95"), (42.0, "M12 4A8 8 0 0 1 19.88 13.39")] {
                path("M20 12a8 8 0 1 1-16 0a8 8 0 1 1 16 0", 9.0, y, ink(0.18), 3.0);
                path(arc, 9.0, y, lit, 3.0);
            }
        }
        3 => {
            block(26.0, 16.0, 80.0, 52.0, 10.0, ink(0.10));
            for (y, charge, name) in [(27.0, 13.0, 28.0), (46.0, 7.0, 20.0)] {
                v.p.stroke(rect(ox + 36.0 * s, oy + (y - 1.0) * s, ox + 60.0 * s, oy + (y + 12.0) * s), 4.0 * s, ink(0.30), 2.0 * s);
                block(40.0, y + 3.0, charge, 5.0, 1.5, lit); block(67.0, y + 3.0, name, 5.0, 2.5, ink(0.30));
            }
        }
        _ => { block(16.0, 22.0, 100.0, 40.0, 10.0, ink(0.10)); block(23.0, 29.0, 26.0, 26.0, 6.0, ink(0.30)); block(57.0, 32.0, 34.0, 4.5, 2.2, ink(0.75)); block(57.0, 47.0, 50.0, 4.0, 2.0, ink(0.30)); block(57.0, 47.0, 22.0, 4.0, 2.0, lit); }
    }
}
/// Grade de cartões (3 por linha; 2 na janela estreita). `add`: os desligados, com o botão de adicionar.
fn widget_grid<'r>(v: &View, list: Vec<usize>, add: bool) -> Row<'r> {
    let (s, cols) = (v.c.s, if v.c.narrow { 2 } else { 3 });
    row((list.len().div_ceil(cols) as f32 * 148.0 - 12.0) * s, move |v, r| {
        let (th, gap) = (v.th, 12.0 * s);
        let cw = (r.right - r.left - (cols - 1) as f32 * gap) / cols as f32;
        let chosen = v.st.w_sel;
        if !add { (v.grp, v.grp_sel) = (WSEL0, chosen.map_or(0, |i| WSEL0 + i as i32)); }
        for (n, &i) in list.iter().enumerate() {
            let (cx, cy) = (r.left + (n % cols) as f32 * (cw + gap), r.top + (n / cols) as f32 * 148.0 * s);
            let q = rect(cx, cy, cx + cw, cy + 136.0 * s);
            let (sel, hh) = (!add && chosen == Some(i), v.hit_r(if add { WADD0 } else { WSEL0 } + i as i32, q, q, 16.0 * s));
            v.card(q, 16.0 * s, 0x1100 + i as i32);
            if hh { v.p.fill(q, 16.0 * s, rgba(if th.dark { 0xFFFFFF } else { 0 }, 0.035)); }
            if sel { if th.neon { v.p.neon(q, 16.0 * s, 0.6); } v.p.stroke(q, 16.0 * s, v.c.acc, 2.0 * s); }
            widget_thumb(v, i, rect(q.left + 6.0 * s, q.top + 6.0 * s, q.right - 6.0 * s, q.top + 90.0 * s), !add);
            let my = q.bottom - 23.0 * s;
            v.p.text(widget_texts()[i].1, rect(q.left + 14.0 * s, my - 13.0 * s, q.right - if add { 44.0 } else { 14.0 } * s, my + 13.0 * s), 13.0, th.text, if sel { MEDIUM } else { NORMAL }, LEFT);
            if add {
                let b = rect(q.right - 38.0 * s, my - 13.0 * s, q.right - 12.0 * s, my + 13.0 * s);
                v.p.fill(b, 13.0 * s, if hh { v.c.acc } else { v.c.card2 });
                v.p.feather("M12 5v14M5 12h14", b, 14.0 * s, if hh { th.on_accent } else { th.text }, 2.0);
            }
        }
        v.grp = 0;
    })
}
fn widgets_page(v: &mut View) {
    let (rh, s) = (rh(v), v.c.s);
    let on = Kind::ALL.map(widgets::on);
    let [w_disk, _, w_ai, w_bat, w_music] = on;
    let (w_on, w_off): (Vec<usize>, Vec<usize>) = (0..5).partition(|&i| on[i]);
    if v.st.w_sel.is_none() { v.st.w_sel = w_on.first().copied(); } // ainda sem escolha: o primeiro ligado
    let none = w_on.is_empty();
    let grid = if none { row(72.0 * s, move |v, r| {
        let cy = (r.top + r.bottom) / 2.0;
        v.p.text(t("Nenhum widget ligado", "No widgets on", "Ningún widget activado"), rect(r.left, cy - 20.0 * s, r.right, cy), 14.0, v.th.text, NORMAL, CENTER);
        v.p.text(t("Escolha um em Adicionar widgets.", "Pick one under Add widgets.", "Elige uno en Añadir widgets."), rect(r.left, cy + s, r.right, cy + 19.0 * s), 12.5, v.th.text2, NORMAL, CENTER);
        }) } else { widget_grid(v, w_on, false) };
    v.section(t("Seus widgets", "Your widgets", "Tus widgets"), vec![grid], !none);

    // ajustes do escolhido; desligado, o painel fica para religar e as linhas não respondem
    if let Some(sel) = v.st.w_sel {
        let (toggle, mut name, tip) = widget_texts()[sel];
        let mut rows = vec![row(rh, move |v, r| { v.label(r, t("Mostrar o widget", "Show the widget", "Mostrar el widget"), tip); v.toggle(toggle, r, on[sel]); })];
        match sel {
            0 => rows.extend([
                dep(w_disk, row(rh, move |v, r| { v.label(r, t("Avisar com pouco espaço", "Warn when space is low", "Avisar con poco espacio"), t("Contorno de destaque quando o disco passa do limite", "Highlighted outline when the disk crosses the limit", "Contorno destacado cuando el disco pasa el límite")); v.toggle(TOG_DISK_WARN, r, read_bool("DiskWarn", true)); })),
                dep(w_disk && read_bool("DiskWarn", true), row(rh, move |v, r| { v.label(r, t("Limite", "Limit", "Límite"), t("Espaço livre mínimo no disco", "Minimum free space on the disk", "Espacio libre mínimo en el disco")); v.step(r, DISK_LIM_MINUS, "%"); })),
                dep(w_disk, row(rh, move |v, r| { v.label(r, t("Discos", "Disks", "Discos"), t("Quais aparecem no widget", "Which ones the widget shows", "Cuáles aparecen en el widget")); v.seg(r, &[t("Só o do Windows", "Windows only", "Solo el de Windows"), t("Todos", "All", "Todos")], read_bool("DiskAll", false) as usize, DISK_ALL0); })),
            ]),
            2 => {
                rows.extend([
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Borda", "Edge", "Borde"), t("Ou arraste o widget até outra borda", "Or drag the widget to another edge", "O arrastra el widget a otro borde"));
                        let sel = match read_dword("AiEdge", 0).min(3) { 0 => 1, 1 => 0, e => e as usize }; // ordem na tela: esquerda, direita, topo, base
                        v.seg(r, &[t("Esquerda", "Left", "Izquierda"), t("Direita", "Right", "Derecha"), t("Topo", "Top", "Arriba"), t("Base", "Bottom", "Abajo")], sel, AI_EDGE0); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Exibição", "Display", "Visualización"), t("Recolhido, o trilho vira uma faixa fina na borda", "Collapsed, the rail becomes a thin strip on the edge", "Recogido, el riel queda como una franja fina en el borde"));
                        v.seg(r, &[t("Sempre exibir", "Always show", "Mostrar siempre"), t("Ao passar o cursor", "On hover", "Al pasar el cursor"), t("Ocultar", "Hide", "Ocultar")], ai_notch::show_mode() as usize, AI_SHOW0); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Limite de atenção", "Warning threshold", "Límite de atención"), t("A partir daqui o anel fica amarelo", "From here the ring turns yellow", "Desde aquí el anillo se pone amarillo")); v.step(r, AI_WARN_MINUS, "%"); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Limite crítico", "Critical threshold", "Límite crítico"), t("A partir daqui o anel fica vermelho", "From here the ring turns red", "Desde aquí el anillo se pone rojo")); v.step(r, AI_CRIT_MINUS, "%"); })),
                ]);
                v.advanced(&mut rows, SEC_AI, vec![
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Tamanho", "Size", "Tamaño"), t("Do trilho; o cartão continua no tamanho normal", "Of the rail; the card keeps its normal size", "Del riel; la tarjeta mantiene su tamaño normal"));
                        v.seg(r, &[t("Pequeno", "Small", "Pequeño"), t("Médio", "Medium", "Mediano"), t("Grande", "Large", "Grande")], read_dword("AiSize", 1).min(2) as usize, AI_SIZE0); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Anel semanal", "Weekly ring", "Anillo semanal"), t("Um segundo anel, mais fino, com a cota da semana", "A second, thinner ring with the weekly quota", "Un segundo anillo, más fino, con la cuota semanal"));
                        v.seg(r, &[t("Desativado", "Off", "Desactivado"), t("Dentro", "Inside", "Dentro"), t("Fora", "Outside", "Fuera")], ai_notch::week_mode() as usize, AI_WEEK0); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Mostrar o restante em vez do usado", "Show what's left instead of used", "Mostrar lo restante en lugar de lo usado"), t("O anel continua enchendo pelo uso", "The ring still fills by usage", "El anillo sigue llenándose por el uso")); v.toggle(AI_SHOW_LEFT, r, read_bool("AiShowLeft", false)); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Cores dos limites", "Threshold colors", "Colores de los límites"), t("75% e 90%", "75% and 90%", "75% y 90%")); v.pill(r, AI_LIM_RESET, t("Restaurar padrões", "Restore defaults", "Restaurar valores"), 0); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Recolher em apps de tela cheia", "Hide in full-screen apps", "Ocultar en apps a pantalla completa"), t("Vídeos, jogos e apresentações", "Videos, games and presentations", "Videos, juegos y presentaciones")); v.toggle(AI_HIDE_FULL, r, read_bool("AiHideFull", true)); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Avisar quando um limite renovar", "Notify when a limit renews", "Avisar cuando un límite se renueve"), t("Um cartão perto do trilho, por 8 segundos", "A card near the rail, for 8 seconds", "Una tarjeta cerca del riel, por 8 segundos")); v.toggle(AI_NOTIFY, r, read_bool("AiResetNotify", true)); })),
                    dep(w_ai && read_bool("AiResetNotify", true), row(rh, move |v, r| { v.label(r, t("Som do aviso", "Notification sound", "Sonido del aviso"), ""); v.toggle(AI_SOUND, r, read_bool("AiResetSound", true)); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Posição", "Position", "Posición"), t("Volta o trilho para o meio da borda", "Moves the rail back to the middle of the edge", "Devuelve el riel al centro del borde")); v.pill(r, AI_RECENTER, t("Recentralizar", "Recenter", "Recentrar"), 0); })),
                    dep(w_ai, row(rh, move |v, r| { v.label(r, t("Aviso de limite renovado", "Limit renewed notice", "Aviso de límite renovado"), t("Mostra o cartão como ele vai aparecer", "Shows the card as it will appear", "Muestra la tarjeta como aparecerá")); v.pill(r, AI_PREVIEW, t("Ver prévia", "Preview", "Ver vista previa"), 0); })),
                    dep(w_ai, row(rh, move |v, r| { let inst = ai_notch::claude_exe().is_none();
                        v.label(r, "Claude Code", if inst { t("Necessário para ler o uso do Claude: instala e abre o login", "Needed to read Claude usage: installs and opens sign-in", "Necesario para leer el uso de Claude: instala y abre el inicio de sesión") } else { t("Instalado. Entre de novo se o login vencer", "Installed. Sign in again if the session expires", "Instalado. Vuelve a iniciar sesión si vence") });
                        v.pill(r, AI_INSTALL, if inst { t("Instalar e entrar", "Install and sign in", "Instalar y entrar") } else { t("Entrar", "Sign in", "Entrar") }, 0); })),
                ]);
            }
            3 => { rows.extend([
                dep(w_bat, row(rh, move |v, r| { v.label(r, t("Fixar na barra de tarefas", "Pin to the taskbar", "Fijar en la barra de tareas"), t("Ícones e porcentagens ao lado da bandeja, como o relógio", "Icons and percentages next to the tray, like the clock", "Íconos y porcentajes junto a la bandeja, como el reloj")); v.toggle(TOG_BAT_DOCK, r, read_bool("BatDocked", false)); })),
                ]); name = t("Bateria dos acessórios", "Accessory battery", "Batería de accesorios"); }
            4 => rows.extend([
                dep(w_music, row(rh, move |v, r| { v.label(r, t("Fixar na barra de tarefas", "Pin to the taskbar", "Fijar en la barra de tareas"), t("Só voltar, tocar/pausar e avançar, ao lado da bandeja", "Just previous, play/pause and next, next to the tray", "Solo anterior, reproducir/pausar y siguiente, junto a la bandeja")); v.toggle(TOG_MUSIC_DOCK, r, read_bool("MusicDocked", false)); })),
                dep(w_music && !read_bool("MusicDocked", false), row(rh, move |v, r| { v.label(r, t("Modo compacto", "Compact mode", "Modo compacto"), t("Uma linha: capa, música e os três botões", "One line: cover, song and the three buttons", "Una línea: portada, canción y los tres botones")); v.toggle(TOG_MUSIC_COMPACT, r, read_bool("MusicCompact", false)); })),
            ]),
            _ => {}
        }
        v.section(name, rows, false);
    }
    if !w_off.is_empty() { let g = widget_grid(v, w_off, true); v.section(t("Adicionar widgets", "Add widgets", "Añadir widgets"), vec![g], true); }
}

// ---------- Ilha ----------
/// Silhueta do Notch encostado no topo: cantos de cima abertos para fora, os de baixo arredondados.
fn notch_shape(v: &View, l: f32, t: f32, r: f32, b: f32, rad: f32, ear: f32) -> windows::core::Result<ID2D1PathGeometry> {
    unsafe {
        let g = v.p.fac.CreatePathGeometry()?;
        let k = g.Open()?;
        let p = |x, y| Vector2 { X: x, Y: y };
        let arc = |fx: f32, fy: f32, vx: f32, vy: f32, x: f32, y: f32| { // sai na direção do canto (vx, vy) e chega em (x, y)
            const K: f32 = 0.5523;
            k.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(fx + (vx - fx) * K, fy + (vy - fy) * K), point2: p(x + (vx - x) * K, y + (vy - y) * K), point3: p(x, y) });
        };
        k.BeginFigure(p(l - ear, t), D2D1_FIGURE_BEGIN_FILLED);
        arc(l - ear, t, l, t, l, t + ear);
        k.AddLine(p(l, b - rad)); arc(l, b - rad, l, b, l + rad, b);
        k.AddLine(p(r - rad, b)); arc(r - rad, b, r, b, r, b - rad);
        k.AddLine(p(r, t + ear)); arc(r, t + ear, r, t, r + ear, t);
        k.EndFigure(D2D1_FIGURE_END_OPEN);
        k.Close()?;
        Ok(g)
    }
}
/// Cartões de ligar e desligar: ícone, nome e, nos blocos, a posição (0 = desligado).
#[allow(clippy::too_many_arguments)]
    fn pick(v: &mut View, r: Rect, cols: usize, id0: i32, icons: &[&str], name: fn(usize) -> &'static str, pos: &dyn Fn(usize) -> usize, full: bool) {
    let (s, th, gap) = (v.c.s, v.th, 10.0 * v.c.s);
    let cw = (r.right - r.left - 32.0 * s - (cols - 1) as f32 * gap) / cols as f32;
    for (i, icon) in icons.iter().enumerate() {
        let (cx, cy) = (r.left + 16.0 * s + (i % cols) as f32 * (cw + gap), r.top + 14.0 * s + (i / cols) as f32 * 74.0 * s);
        let q = rect(cx, cy, cx + cw, cy + 64.0 * s);
        let (at, hh) = (pos(i), v.hit_r(id0 + i as i32, q, q, 14.0 * s));
        let on = at != 0;
        let a = if !on && full { 0.45 } else { 1.0 }; // já há 3: tire um para pôr este
        v.p.fill(q, 14.0 * s, fade(if hh { mix(v.c.card2, th.text, 0.06) } else { v.c.card2 }, a));
        if on { v.p.stroke(rect(q.left + s, q.top + s, q.right - s, q.bottom - s), 13.0 * s, v.c.acc, 2.0 * s); }
        let ink = fade(if on { th.text } else { th.text2 }, a);
        v.p.feather(icon, rect(q.left, q.top + 10.0 * s, q.right, q.top + 30.0 * s), 18.0 * s, ink, 1.7);
        v.p.text(name(i), rect(q.left + 6.0 * s, q.top + 35.0 * s, q.right - 6.0 * s, q.top + 55.0 * s), 13.0, ink, if on { MEDIUM } else { NORMAL }, CENTER);
        if on && id0 == ISLE_BLK0 { v.p.text(&at.to_string(), rect(q.right - 28.0 * s, q.top + 6.0 * s, q.right - 12.0 * s, q.top + 24.0 * s), 12.0, th.text2, MEDIUM, RIGHT); }
    }
}
fn ilha(v: &mut View) {
    let (rh, s, narrow, isle) = (rh(v), v.c.s, v.c.narrow, island::on());
    let rows = vec![
        row(rh, move |v, r| { v.label(r, t("Mostrar a ilha", "Show the island", "Mostrar la isla"), t("Hora, música, agenda, arquivos e uso de IA na borda da tela", "Time, music, agenda, files and AI usage at the screen edge", "Hora, música, agenda, archivos y uso de IA en el borde de la pantalla")); v.toggle(TOG_ISLE, r, isle); }),
        dep(isle, row(150.0 * s, move |v, r| { // formato: dois cartões com miniatura
            let (gap, pill) = (12.0 * s, island::pill() as i32);
            let cw = (r.right - r.left - 32.0 * s - gap) / 2.0;
            (v.grp, v.grp_sel) = (ISLE_FORM0, ISLE_FORM0 + pill);
            for i in 0..2 {
                let cx = r.left + 16.0 * s + i as f32 * (cw + gap);
                let q = rect(cx, r.top + 14.0 * s, cx + cw, r.bottom - 14.0 * s);
                let f = rect(q.left + 5.0 * s, q.top + 5.0 * s, q.right - 5.0 * s, q.top + 89.0 * s);
                let (sel, hh) = (pill == i, v.hit_r(ISLE_FORM0 + i, q, q, 14.0 * s));
                v.p.thumb_card(q, f.bottom, if i == 0 { "Notch" } else { t("Pílula", "Pill", "Píldora") }, sel, hh, v.c.card2);
                v.p.fill(f, 10.0 * s, v.c.field); if v.c.claro { v.p.stroke(f, 10.0 * s, v.c.line, s); }
                let mx = (f.left + f.right) / 2.0;
                v.p.fill(rect(mx - 80.0 * s, f.top + 46.0 * s, mx + 80.0 * s, f.bottom), 9.0 * s, fade(v.th.text, 0.10)); // janela embaixo
                let lit = mix(fade(v.th.text, 0.75), v.c.acc, v.p.a((ISLE_FORM0 + i) * 4 + 3, b2f(sel), 200.0, false, false));
                if i == 1 { v.p.fill(rect(mx - 44.0 * s, f.top + 9.0 * s, mx + 44.0 * s, f.top + 26.0 * s), 8.5 * s, lit); }
                else if let Ok(g) = notch_shape(v, mx - 45.0 * s, f.top, mx + 45.0 * s, f.top + 19.0 * s, 9.0 * s, 7.0 * s) { v.p.fill_geometry(&g, lit); }
            }
            v.grp = 0;
        })),
        dep(isle, row(rh, move |v, r| { v.label(r, t("Posição", "Position", "Posición"), t("Arraste a ilha para qualquer ponto da borda. Escolher aqui põe no meio", "Drag the island to any point of the edge. Choosing here centers it", "Arrastra la isla a cualquier punto del borde. Elegir aquí la centra")); v.seg(r, &[t("Topo", "Top", "Arriba"), t("Base", "Bottom", "Abajo"), t("Esquerda", "Left", "Izquierda"), t("Direita", "Right", "Derecha")], island::place().edge as usize, ISLE_EDGE0); })),
        dep(isle, row(rh, move |v, r| { v.label(r, t("Ocultar sozinha", "Auto-hide", "Ocultar automáticamente"), t("Some e volta quando o cursor chega à borda", "Hides and comes back when the cursor reaches the edge", "Se oculta y vuelve cuando el cursor llega al borde")); v.toggle(TOG_ISLE_HIDE, r, island::hides()); })),
        dep(isle, row(rh, move |v, r| { v.label(r, t("Abrir a ilha", "Open the island", "Abrir la isla"), ""); v.seg(r, &[t("Ao clicar", "On click", "Al hacer clic"), t("Ao passar o cursor", "On hover", "Al pasar el cursor")], island_open::hover() as usize, ISLE_OPEN0); })),
        dep(isle, row(rh, move |v, r| { // um botão por monitor, o principal primeiro; pode escolher mais de um
            let mons = island::monitors();
            let n = mons.len().min(4);
            v.label(r, t("Monitores", "Monitors", "Monitores"), if n > 1 { t("Uma ilha em cada monitor escolhido", "One island on each chosen monitor", "Una isla en cada monitor elegido") } else { t("Com mais de um monitor, você escolhe em quais ela aparece", "With more than one monitor, you choose where it appears", "Con más de un monitor, eliges en cuáles aparece") });
            let mut x = r.right - 16.0 * s;
            for (i, m) in mons[..n].iter().enumerate().rev() {
                let name = if m.primary { t("Principal", "Main", "Principal").to_string() } else { format!("Monitor {}", i + 1) };
                x = v.button(x, (r.top + r.bottom) / 2.0, ISLE_MON0 + i as i32, &name, m.chosen() as i32, 120.0 * s) - 8.0 * s;
            }
            v.ctl = x + 8.0 * s;
        })),
        dep(isle, row(rh, move |v, r| { v.label(r, t("Tamanho", "Size", "Tamaño"), t("Vale para a ilha fechada e para a aberta", "Applies to the closed and the open island", "Vale para la isla cerrada y para la abierta")); v.step(r, ISLE_SIZE_MINUS, "%"); })),
        dep(isle, row(rh, move |v, r| { v.label(r, t("Velocidade", "Speed", "Velocidad"), t("Só das animações da ilha", "Only for the island's animations", "Solo de las animaciones de la isla")); v.seg(r, &[t("Lenta", "Slow", "Lenta"), "Normal", t("Rápida", "Fast", "Rápida")], island::speed() as usize, ISLE_SPEED0); })),
    ];
    v.section(t("Aparência", "Appearance", "Apariencia"), rows, false);
    let rows = vec![dep(isle, row(92.0 * s, |v, r| pick(v, r, 5, ISLE_TAB0, &island_open::TAB_ICONS, island_open::tab_name, &|i| island_open::tab_on(i) as usize, false)))];
    v.section(t("Abas", "Tabs", "Pestañas"), rows, false);
    let blocks = island_open::blocks();
    let title = tf!(("Blocos do Início · {} de 3", "Home blocks · {} of 3", "Bloques de Inicio · {} de 3"), blocks.len());
    let cols = if narrow { 2 } else { 3 };
    let rows = vec![dep(isle, row((6_usize.div_ceil(cols) as f32 * 74.0 + 18.0) * s, move |v, r| pick(v, r, cols, ISLE_BLK0, &island_open::BLOCK_ICONS, island_open::block_name, &|i| blocks.iter().position(|b| *b == i).map_or(0, |p| p + 1), blocks.len() >= 3)))];
    v.section(&title, rows, false);
    let rows = vec![
        dep(isle, row(rh, move |v, r| { v.label(r, t("Atividade ao vivo", "Live activity", "Actividad en vivo"), t("Fechada, a ilha mostra gravação, conversão, foco, compromisso ou música, nessa ordem", "When closed, the island shows recording, conversion, focus, appointment or music, in that order", "Cerrada, la isla muestra grabación, conversión, foco, cita o música, en ese orden")); v.toggle(TOG_ISLE_LIVE, r, island::live()); })),
        dep(isle, row(rh, move |v, r| { v.label(r, t("Avisos do Claude Code", "Claude Code alerts", "Avisos de Claude Code"), t("Avisa quando ele termina ou precisa de resposta. Antes de ligar, mostra o que muda no Claude Code", "Tells you when it finishes or needs an answer. Before turning on, shows what changes in Claude Code", "Avisa cuando termina o necesita una respuesta. Antes de activar, muestra qué cambia en Claude Code")); v.toggle(TOG_ISLE_CLAUDE, r, claude_ui::on()); })),
        dep(isle, row(rh, move |v, r| { v.label(r, t("Receber arquivos arrastados", "Receive dragged files", "Recibir archivos arrastrados"), t("Leve um arquivo até a ilha para guardar ou converter", "Drag a file onto the island to save or convert it", "Lleva un archivo hasta la isla para guardarlo o convertirlo")); v.toggle(TOG_ISLE_DROP, r, island_files::receives()); })),
    ];
    v.section(t("Comportamento", "Behavior", "Comportamiento"), rows, false);
}

// ---------- Wall Engine: chuva, WallClock e calendário no papel de parede ----------
fn wall(v: &mut View, c: &Config) {
    let (rh, s) = (rh(v), v.c.s);
    let mut rows = vec![];
    rows.push(row(rh, move |v, r| {
        v.label(r, "LiveWallpaper", t("Papel de parede animado, atrás dos ícones", "Animated wallpaper, behind the icons", "Fondo animado, detrás de los iconos"));
        v.seg(r, &[t("Desligado", "Off", "Apagado"), "Into_the_Matrix", "The_Eye"], if c.eye_on { 2 } else if c.rain_enabled { 1 } else { 0 }, LIVE0);
    }));
    if c.eye_on {
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Grade de pontos", "Dot grid", "Rejilla de puntos"), t("O olho segue o cursor", "The eye follows the cursor", "El ojo sigue el cursor"));
            v.seg(r, &[t("Fina", "Fine", "Fina"), t("Grossa", "Coarse", "Gruesa")], c.eye_grid as usize, EYE_GRID0);
        }));
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Tamanho do olho", "Eye size", "Tamaño del ojo"), t("30% a 100%, sempre no centro", "30% to 100%, always centered", "30% a 100%, siempre en el centro"));
            v.step(r, EYE_SIZE_MINUS, "%");
        }));
    }
    if c.rain_enabled {
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Cor da chuva", "Rain color", "Color de la lluvia"), t("Escolha a cor dos caracteres", "Choose character color", "Elige el color de los caracteres"));
            let b = v.rbox(r, 180.0 * s, 30.0);
            let cy = (b.top + b.bottom) / 2.0;
            let chosen = RAIN_COLORS.iter().position(|x| *x == c.rain_color);
            (v.grp, v.grp_sel) = (RAIN_COLOR0, chosen.map_or(RAIN_COLOR_CUSTOM, |i| RAIN_COLOR0 + i as i32));
            for i in 0..6 { // cinco prontas e a personalizada
                let (dot, ring) = v.swatch(b.left + 6.0 * s + i as f32 * 30.0 * s, cy);
                let hh = v.hit(RAIN_COLOR0 + i as i32, ring);
                if i < 5 { sample(v, dot, ring, chosen == Some(i), hh, rgb(RAIN_COLORS[i]), None); }
                else { let sel = chosen.is_none(); sample(v, dot, ring, sel, hh, if sel { rgb(c.rain_color) } else { v.c.line }, Some(if sel { rgb(0x0E1014) } else { v.th.text })); }
            }
            v.grp = 0;
        }));
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Opacidade", "Opacity", "Opacidad"), t("5% a 60%", "5% to 60%", "5% a 60%"));
            v.step(r, RAIN_OPACITY_MINUS, "%");
        }));
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Ciclo do loop", "Loop cycle", "Ciclo del bucle"), t("10s a 40s (passos de 5s)", "10s to 40s (5s steps)", "10s a 40s (pasos de 5s)"));
            v.step(r, RAIN_CYCLE_MINUS, "s");
        }));
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Cabeça", "Head", "Cabeza"), t("0% a 60% da coluna", "0% to 60% of column", "0% a 60% de la columna"));
            v.step(r, RAIN_HEAD_MINUS, "%");
        }));
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Caracteres", "Characters", "Caracteres"), t("Conjunto de caracteres da chuva", "Character set for rain", "Conjunto de caracteres de la lluvia"));
            v.seg(r, &[t("Katakana", "Katakana", "Katakana"), t("Latin", "Latin", "Latino"), t("Personalizado", "Custom", "Personalizado")], c.rain_charset as usize, RAIN_CHAR0);
        }));
        rows.push(row(rh, move |v, r| {
            v.label(r, t("FPS", "FPS", "FPS"), t("Taxa de quadros da animação", "Animation frame rate", "Tasa de fotogramas de la animación"));
            v.seg(r, &["20", "24", "30"], if c.rain_fps == 20 { 0 } else if c.rain_fps == 24 { 1 } else { 2 }, RAIN_FPS0);
        }));
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Caracteres personalizados", "Custom characters", "Caracteres personalizados"), t("Clique para editar (máx 100 caracteres)", "Click to edit (max 100 chars)", "Haz clic para editar (máx 100 caracteres)"));
            v.pill(r, RAIN_CUSTOM_CHARS, if c.rain_custom_chars.is_empty() { t("(vazio - usa Katakana)", "(empty - uses Katakana)", "(vacío - usa Katakana)") } else { &c.rain_custom_chars }, 0);
        }));
    }
    rows.push(row(rh, move |v, r| {
        v.label(r, "WallClock", t("Relógio grande no centro do papel de parede", "Big clock in the middle of the wallpaper", "Reloj grande en el centro del fondo"));
        v.toggle(WC_ON, r, c.wc_on); }));
    if c.wc_on {
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Fonte", "Font", "Fuente"), "");
            let mut f = if c.wc_font.is_empty() { theme::font() } else { c.wc_font.clone() };
            if c.wc_font_weight >= 700 { f += t(" Negrito", " Bold", " Negrita"); }
            if c.wc_font_italic { f += t(" Itálico", " Italic", " Cursiva"); }
            v.pill(r, WC_FONT, &f, 0);
        }));
        rows.push(row(rh, move |v, r| {
            v.label(r, t("Cores", "Colors", "Colores"), t("Até 3, em degradê de cima para baixo", "Up to 3, as a top-to-bottom gradient", "Hasta 3, en degradado de arriba abajo"));
            let b = v.rbox(r, 154.0 * s, 30.0);
            let cy = (b.top + b.bottom) / 2.0;
            for i in 0..c.wc_count as usize { color_dot(v, b.left + 17.0 * s + i as f32 * 30.0 * s, cy, WC_COL0 + i as i32, c.wc_color[i], 0.2); }
            for (id, sign, can, x) in [(WC_COL_MINUS, "−", c.wc_count > 1, 60.0), (WC_COL_PLUS, "+", c.wc_count < 3, 30.0)] {
                let bx = b.right - x * s;
                let q = rect(bx, cy - 13.0 * s, bx + 26.0 * s, cy + 13.0 * s);
                let hh = can && v.hit(id, q);
                v.p.fill(q, 13.0 * s, rgba(0xFFFFFF, if hh { 0.14 } else { 0.06 }));
                v.p.text(sign, q, 14.0, if can { v.th.text } else { v.th.text2 }, MEDIUM, CENTER);
            }
        }));
        rows.push(row(rh, move |v, r| { v.label(r, t("Opacidade", "Opacity", "Opacidad"), t("10% a 100%", "10% to 100%", "10% a 100%")); v.step(r, WC_OP_MINUS, "%"); }));
        rows.push(row(rh, move |v, r| { v.label(r, t("Tamanho", "Size", "Tamaño"), t("1% a 100% da largura, sempre centralizado", "1% to 100% of the width, always centered", "1% a 100% del ancho, siempre centrado")); v.step(r, WC_SIZE_MINUS, "%"); }));
        rows.push(row(rh, move |v, r| { v.label(r, t("Modo vidro", "Glass mode", "Modo vidrio"), t("Os números mostram o papel de parede desfocado", "The digits show the blurred wallpaper", "Los números muestran el fondo desenfocado")); v.toggle(WC_GLASS, r, c.wc_glass); }));
    }
    rows.push(row(rh, move |v, r| {
        v.label(r, t("Calendário no fundo", "Background calendar", "Calendario en el fondo"), t("Arraste para mover, puxe os cantos para o tamanho, clique num dia para a Agenda", "Drag to move, pull the corners to resize, click a day for the Agenda", "Arrastra para mover, tira de las esquinas para el tamaño, clic en un día para la Agenda"));
        v.toggle(CAL_ON, r, c.cal_on); }));
    if c.cal_on {
        let dot = |v: &mut View, r: Rect, id: i32, c: u32| { let b = v.rbox(r, 30.0 * s, 30.0); color_dot(v, (b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0, id, c, 0.25); };
        rows.push(row(rh, move |v, r| { v.label(r, t("Cor do box", "Box color", "Color de la caja"), ""); dot(v, r, CAL_BOX, c.cal_box); }));
        rows.push(row(rh, move |v, r| { v.label(r, t("Opacidade do box", "Box opacity", "Opacidad de la caja"), t("0% a 90%", "0% to 90%", "0% a 90%")); v.step(r, CAL_OP_MINUS, "%"); }));
        rows.push(row(rh, move |v, r| { v.label(r, t("Cor dos números", "Number color", "Color de los números"), ""); dot(v, r, CAL_NUM, c.cal_num); }));
        rows.push(row(rh, move |v, r| { v.label(r, t("Cores e tamanho originais", "Original colors and size", "Colores y tamaño originales"), t("Volta ao padrão Classic", "Back to the Classic default", "Vuelve al estándar Classic")); v.pill(r, CAL_RESET, t("Restaurar", "Restore", "Restaurar"), 0); }));
    }
    v.section("", rows, false);
}

// ---------- Teclado: uma linha por ação, com ícone, nome, descrição, tecla e restaurar ----------
fn key_text(v: &View, r: Rect, ico: &str, name: &str, desc: &str, bad: bool) { // o texto usa o espaço até ctl
    let (s, cy) = (v.c.s, (r.top + r.bottom) / 2.0);
    let tx = r.left + 52.0 * s;
    v.p.feather(ico, rect(r.left + 16.0 * s, cy - 10.0 * s, r.left + 36.0 * s, cy + 10.0 * s), 20.0 * s, v.th.text, 1.6);
    v.p.text(name, rect(tx, cy - 20.0 * s, v.ctl - 12.0 * s, cy), 14.0, v.th.text, NORMAL, LEFT);
    v.p.text(desc, rect(tx, cy + s, v.ctl - 12.0 * s, cy + 19.0 * s), 12.5, if bad { v.c.danger } else { v.th.text2 }, NORMAL, LEFT);
}
fn teclado(v: &mut View, k: &Opts) {
    let (rh, s) = (rh(v), v.c.s);
    let kt = [ // na mesma ordem de KEYS
        (HK_CLEAN, "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M10 11v6M14 11v6", t("Abrir a Limpeza do PC", "Open PC Cleanup", "Abrir la Limpieza del PC"), t("Acha temporários e caches para apagar", "Finds temporary files and caches to delete", "Encuentra temporales y cachés para borrar")),
        (HK_OCR, "M4 7V4h16v3M9 20h6M12 4v16", t("Ler texto da tela - OCR", "Read screen text - OCR", "Leer texto de la pantalla - OCR"), if k.ocr { t("Arraste sobre a tela e o texto é copiado", "Drag over the screen and the text is copied", "Arrastra sobre la pantalla y el texto se copia") } else { t("O OCR está desligado em Ferramentas", "OCR is turned off in Tools", "El OCR está desactivado en Herramientas") }),
        (HK_REC, "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0", t("Gravar tela", "Record screen", "Grabar pantalla"), t("Abre a barra de gravação", "Opens the recording bar", "Abre la barra de grabación")),
        (HK_AGENDA, island_open::TAB_ICONS[2], t("Abrir a Agenda", "Open the Agenda", "Abrir la Agenda"), t("Seus compromissos e lembretes", "Your appointments and reminders", "Tus citas y recordatorios")),
        (HK_FOCUS, "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M12 6v6l4 2", t("Iniciar o Foco", "Start Focus", "Iniciar el Foco"), t("Começa o Pomodoro; de novo, pausa ou continua", "Starts the Pomodoro; again, pauses or resumes", "Empieza el Pomodoro; otra vez, pausa o continúa")),
        (HK_PLAY, island_open::TAB_ICONS[1], t("Tocar ou pausar", "Play or pause", "Reproducir o pausar"), t("A música do Spotify, YouTube e outros", "Music from Spotify, YouTube and others", "La música de Spotify, YouTube y otros")),
        (HK_CLIP, "M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1", t("Abrir a área de transferência", "Open the clipboard", "Abrir el portapapeles"), t("O histórico do que você copiou", "The history of what you copied", "El historial de lo que copiaste")),
        (HK_SETTINGS, ICO[PG_GERAL as usize], t("Abrir as Configurações", "Open Settings", "Abrir la Configuración"), t("Esta janela", "This window", "Esta ventana"))
    ];
    let rows = (0..KEYS.len()).filter(|&i| KEYS[i].available()).map(|i| row(60.0 * s, move |v, r| {
        let ((id, ico, name, desc), g, th, cy) = (kt[i], &KEYS[i], v.th, (r.top + r.bottom) / 2.0);
        let key = g.get();
        let changed = key != g.def;
        let q = rect(r.right - 44.0 * s, cy - 16.0 * s, r.right - 12.0 * s, cy + 16.0 * s);
        let rest = HK_REST0 + i as i32;
        let hh = changed && v.hit_r(rest, q, q, 16.0 * s);
        if hh { v.p.fill(q, 16.0 * s, v.c.card2); }
        if changed && (hh || v.st.focus == rest) {
            let def = if g.def != 0 { global_keys::name(g.def) } else { t("sem tecla", "no key", "sin tecla").into() };
            v.st.tip = Tip { text: format!("{}{def}", t("Restaurar: ", "Restore: ", "Restaurar: ")), at: q, side: false };
        }
        v.p.feather("M1 4v6h6M3.51 15a9 9 0 1 0 2.13-9.36L1 10", q, 16.0 * s, fade(if hh { th.text } else { th.text2 }, if changed { 1.0 } else { 0.35 }), 1.7);
        v.ctl = v.hotkey_box(id, key, q.left - 10.0 * s, cy);
        let (mut desc, mut bad) = (desc.to_string(), true);
        if v.st.cap == id { // o Windows entrega a tecla só ao dono dela
            (desc, bad) = (t("Ctrl, Alt ou Win + tecla. Nada mudou? Outro programa já usa.", "Ctrl, Alt or Win + key. Nothing changed? Another program uses it.", "Ctrl, Alt o Win + tecla. ¿Nada cambió? Otro programa ya la usa.").into(), false);
        } else if let Some((tried, clash)) = v.refused(i) { // recusado agora: diz a combinação e quem já usa
            desc = global_keys::name(tried) + &match clash {
                Clash::Action(j) => format!("{}{}", t(" já é de: ", " is already used by: ", " ya es de: "), kt[j].2),
                Clash::Program => t(" já está em uso por outro programa", " is already used by another program", " ya lo usa otro programa").into(),
            };
        } else if global_keys::taken(i) { desc = t("Outro programa já usa esta tecla. Escolha outra.", "Another program already uses this key. Pick another one.", "Otro programa ya usa esta tecla. Elige otra.").into(); } else { bad = false; }
        key_text(v, r, ico, name, &desc, bad);
    })).collect();
    v.section(t("Seus atalhos", "Your shortcuts", "Tus atajos"), rows, false);
    let fixed = |keys: &'static str, pg: i32, name: &'static str, desc: &'static str| row(60.0 * s, move |v, r| { // teclas que não mudam
        v.ctl = v.keycaps(r.right - 16.0 * s, (r.top + r.bottom) / 2.0, &[keys]);
        key_text(v, r, ICO[pg as usize], name, desc, false);
    });
    let mut rows = vec![fixed(t("Espaço", "Space", "Espacio"), PG_VER, t("Pré-visualizar o arquivo", "Preview the file", "Vista previa del archivo"), t("Selecione um arquivo e aperte Espaço", "Select a file and press Space", "Selecciona un archivo y pulsa Espacio"))];
    if !lite() { rows.push(fixed("Alt", PG_CONV, t("Conversão rápida", "Quick conversion", "Conversión rápida"), t("Selecione arquivos e segure Alt", "Select files and hold Alt", "Selecciona archivos y mantén Alt"))); }
    v.section(t("Fixos", "Fixed", "Fijos"), rows, false);
    let rows = vec![row(rh, move |v, r| { v.label(r, t("Restaurar atalhos", "Restore shortcuts", "Restaurar atajos"), t("Volta todos os atalhos ao padrão do Vizu. Esc cancela uma gravação.", "Returns all shortcuts to Vizu's defaults. Esc cancels a recording.", "Vuelve todos los atajos al estándar de Vizu. Esc cancela una grabación.")); v.pill(r, KEYS_RESET, t("Restaurar", "Restore", "Restaurar"), 0); })];
    v.section(t("Padrão", "Default", "Estándar"), rows, false);
}

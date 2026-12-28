//! Fonte: InstallerUi.h. Uma janela só para escolher a edição, acompanhar a instalação e terminar.
use crate::win::{self, Place, Window};
use std::cell::RefCell;
use vizu_core::{error::{Error, Res}, i18n::t, reg::{self, Edition}, ui::*, vector_bundle::{self, Progress}, win::{take_box, Com, Target}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Dwm::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Gdi::*},
    UI::{Controls::WM_MOUSELEAVE, HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

const CHANGED: u32 = WM_APP + 180;
const FINISHED: u32 = WM_APP + 181;
const MAIN: i32 = 2;
const CANCEL: i32 = 3;
const UNINSTALL: i32 = 4;
const EDITION: i32 = 10; // 10 a 12

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page { #[default] Choose, Working, Done }
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Outcome { #[default] Closed, Failed, Installed, Uninstall }

pub struct State {
    pub page: Page, pub edition: Edition, pub installed: bool, pub success: bool,
    /// Só mostra as telas: Instalar não faz nada.
    pub preview: bool,
    pub percent: u32, pub phase: String, pub error: String, pub dl: Progress,
    pub hot: i32, pub focus: i32, pub result: Outcome,
    pub hits: Vec<(i32, Rect)>,
    pub surface: Surface,
}
impl Default for State {
    fn default() -> Self {
        Self { page: Page::Choose, edition: Edition::Standard, installed: false, success: false, preview: false, percent: 0, phase: String::new(), error: String::new(), dl: Progress::default(),
            hot: 0, focus: MAIN, result: Outcome::Closed, hits: vec![], surface: Surface::default() }
    }
}
thread_local! { static UI: RefCell<State> = RefCell::default(); }

/// Fundo do protótipo: degradê grafite (170°) com grão, pontinhos claros e finos em mosaico.
fn background(rt: &ID2D1RenderTarget, w: f32, h: f32) {
    let all = rect(0.0, 0.0, w, h);
    unsafe {
        let stops = [(0.0, 0x283039), (0.5, 0x1B2029), (1.0, 0x030406)].map(|(position, c)| D2D1_GRADIENT_STOP { position, color: rgb(c) });
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: windows_numerics::Vector2 { X: w * 0.41, Y: 0.0 }, endPoint: windows_numerics::Vector2 { X: w * 0.59, Y: h } };
        match rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).and_then(|c| rt.CreateLinearGradientBrush(&line, None, &c)) {
            Ok(b) => rt.FillRectangle(&all, &b),
            Err(_) => rt.Clear(Some(&rgb(0x1B2029))),
        }
        const N: u32 = 96;
        let mut seed = 20260501u32;
        let px: Vec<u32> = (0..N * N).map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if (seed >> 16) & 0xFF > 246 { 24 * 0x01010101 } else { 0 } // ~4% dos pixels, bem fracos
        }).collect();
        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        let wrap = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
        if let Ok(b) = rt.CreateBitmap(D2D_SIZE_U { width: N, height: N }, Some(px.as_ptr() as _), N * 4, &bp).and_then(|b| rt.CreateBitmapBrush(&b, Some(&wrap), None)) { rt.FillRectangle(&all, &b); }
    }
}

/// Medidas do protótipo aprovado do instalador (docs/design/prototipo/Inst-*-copia).
const CAPTION: f32 = 12.0;
const BODY: f32 = 14.0;
const TITLE: f32 = 20.0;
const SECTION: f32 = 11.0;
const ORANGE: u32 = 0xFF6633;
const INK: u32 = 0x0A0B0D;
/// (tecla, texto antes dela, título, explicação, largura da tecla)
type Tip<'a> = (&'a str, &'a str, &'a str, &'a str, f32);

struct Draw<'a> { p: Painter<'a>, ph: Painter<'a>, s: f32, hot: i32, hits: Vec<(i32, Rect)> }
impl Draw<'_> {
    fn r(&self, x: f32, y: f32, right: f32, bottom: f32) -> Rect { rect(x * self.s, y * self.s, right * self.s, bottom * self.s) }
    fn hit(&mut self, id: i32, r: Rect) -> bool { self.hits.push((id, r)); self.hot == id }
    /// Botão laranja com brilho: camadas que enfraquecem para fora. Termina em `right`.
    fn primary(&mut self, right: f32, y: f32, label: &str) {
        let (p, s) = (&self.p, self.s);
        let w = p.measure(label, CAPTION * 1.25, BOLD) / s + 96.0 * s;
        let r = self.r(right - w, y, right, y + 48.0);
        let hot = self.hit(MAIN, r);
        let (p, radius) = (&self.p, Tokens::R_CHIP * s);
        for i in 1..=12 { let g = 48.0 * s * i as f32 / 12.0; p.fill(rect(r.left - g, r.top - g + 12.0 * s, r.right + g, r.bottom + g + 12.0 * s), radius + g, rgba(ORANGE, 0.32 / 12.0)); }
        p.stroke(r, radius, rgba(ORANGE, 0.6), s);
        p.fill(r, radius, p.th.accent);
        if hot { p.fill(r, radius, rgba(0xFFFFFF, 0.14)); }
        p.text(label, r, CAPTION * 1.25, p.th.on_accent, BOLD, CENTER);
    }
    /// Cancelar: contorno cinza de 2 px. Devolve a borda direita, para alinhar o resto do rodapé.
    fn cancel(&mut self, x: f32) -> f32 {
        let (s, label) = (self.s, t("Cancelar", "Cancel", "Cancelar"));
        let right = x + self.p.measure(label, CAPTION * 1.25, NORMAL) / s + 72.0 * s;
        let r = self.r(x, 548.0, right, 596.0);
        let hot = self.hit(CANCEL, r);
        let p = &self.p;
        if hot { p.fill(r, Tokens::R_CHIP * s, rgba(0xFFFFFF, 0.08)); }
        p.stroke(r, Tokens::R_CHIP * s, rgb(0x7A808A), 2.0 * s);
        p.text(label, r, CAPTION * 1.25, if hot { p.th.text } else { p.th.text2 }, NORMAL, CENTER);
        right
    }
    /// Tecla: moldura externa de 1,5 px e interna com lábio inferior de 9 px.
    fn keycap(&self, r: Rect, label: &str) {
        let (p, s, radius) = (&self.p, self.s, Tokens::R_CONTROL * self.s);
        p.stroke(r, radius, rgba(ORANGE, 0.22), 6.0 * s);
        p.stroke(r, radius, p.th.accent, 1.5 * s);
        let inside = rect(r.left + 4.0 * s, r.top + 3.0 * s, r.right - 4.0 * s, r.bottom - 9.0 * s);
        p.stroke(inside, inner_radius(Tokens::R_CONTROL, 4.0) * s, p.th.accent, 1.5 * s);
        self.ph.text_spaced(label, inside, CAPTION * 1.16, p.th.accent, BOLD, 0.1);
    }
    fn panel(&self, r: Rect) { let radius = Tokens::R_CARD * self.s; self.p.fill(r, radius, rgba(0xFFFFFF, 0.05)); self.p.stroke(r, radius, rgba(0xFFFFFF, 0.10), self.s); }
    fn head(&self, y: f32, l: f32, r: f32, title: &str) { self.ph.text(title, self.r(l, y, r, y + 36.0), TITLE, self.p.th.text, BOLD, LEFT); }
    fn note(&self, y: f32, l: f32, r: f32, text: &str) { self.p.text(text, self.r(l, y, r, y + 22.0), CAPTION, self.p.th.text2, NORMAL, LEFT); }

    fn choose(&mut self, u: &State, l: f32, r: f32) {
        let s = self.s;
        self.head(102.0, l, r, if u.installed { t("Atualize ou troque a versão:", "Update or switch edition:", "Actualiza o cambia la versión:") } else { t("Escolha uma versão:", "Choose an edition:", "Elige una versión:") });
        self.note(146.0, l, r, t("Para trocar depois, rode o instalador de novo.", "To switch later, run the installer again.", "Para cambiar después, ejecuta el instalador de nuevo."));
        let terms = t("Ao instalar, você aceita os Termos de uso e a Privacidade (veja em Configurações › Sistema).", "By installing, you accept the Terms of use and Privacy (see Settings › System).", "Al instalar, aceptas los Términos de uso y la Privacidad (ver Configuración › Sistema).");
        self.p.text(terms, self.r(l, 168.0, r, 188.0), CAPTION, self.p.th.text2, NORMAL, LEFT);
        let editions = [
            ("Lite", t("Prévia com Espaço e miniaturas", "Space preview and thumbnails", "Vista con Espacio y miniaturas"), "2 MB"),
            ("Vizu", t("Converter, menu circular, PDF, OCR, relógio e agenda", "Convert, radial menu, PDF, OCR, clock and calendar", "Convertir, menú circular, PDF, OCR, reloj y agenda"), "2 MB"),
            ("Vizu Ultra", t("Tudo do Vizu, mais SVG e EPS vetoriais a partir de CDR", "All of Vizu, plus vector SVG and EPS from CDR", "Todo lo de Vizu, más SVG y EPS vectoriales desde CDR"), t("+ 100 MB de download", "+ 100 MB download", "+ 100 MB de descarga")),
        ];
        let (top, row, line) = (194.0, 76.0, rgba(0xFFFFFF, 0.12));
        for (i, (name, desc, size)) in editions.into_iter().enumerate() {
            let (y, sel, ultra) = (top + i as f32 * row, u.edition as usize == i, i == 2);
            let hot = self.hit(EDITION + i as i32, self.r(l, y, r, y + row));
            let (p, text, text2) = (&self.p, self.p.th.text, self.p.th.text2);
            if hot { p.fill(self.r(l - 12.0 * s, y + 4.0 * s, r + 12.0 * s, y + row - 4.0 * s), inner_radius(Tokens::R_CONTROL, 4.0) * s, rgba(0xFFFFFF, 0.04)); }
            p.fill(self.r(l, y, r, y + 1.0), 0.0, line);
            let (dot, chip) = (self.r(l + 4.0 * s, y + 29.0, l + 20.0 * s, y + 47.0), inner_radius(Tokens::R_CHIP, 4.0) * s);
            if sel {
                p.neon(dot, Tokens::R_CHIP * s, 1.0);
                p.fill(dot, Tokens::R_CHIP * s, p.th.accent);
                p.fill(self.r(l + 8.0 * s, y + 33.0, l + 16.0 * s, y + 43.0), chip, rgb(INK));
                p.fill(self.r(l + 16.0 * s, y + 35.0, l + 28.0 * s, y + 41.0), chip * 0.6, p.th.accent);
            } else { p.stroke(dot, Tokens::R_CHIP * s, if hot { text } else { text2 }, 1.5 * s); }
            let right = r - 150.0;
            p.text(name, self.r(l + 38.0, y + 16.0, right - 16.0, y + 40.0), SECTION * 1.5, text, SEMI_BOLD, LEFT);
            p.text(desc, self.r(l + 38.0, y + 40.0, right - 16.0, y + 60.0), BODY, text2, NORMAL, LEFT);
            p.text(size, self.r(right, y + 24.0, r, y + 42.0), CAPTION, if ultra { text } else { text2 }, NORMAL, LEFT);
            p.fill(self.r(right, y + 44.0, r, y + 48.0), 2.0 * s, line);
            let fill = self.r(right, y + 44.0, right + if ultra { 150.0 } else { 4.0 }, y + 48.0);
            if ultra && sel { p.neon(fill, 2.0 * s, 1.0); }
            p.fill(fill, 2.0 * s, if i == 0 { text2 } else { p.th.accent });
        }
        let end = top + 3.0 * row;
        self.p.fill(self.r(l, end, r, end + 1.0), 0.0, line);
        self.note(end + 26.0, l, r, if u.edition == Edition::Lite { t("O Lite não tem menu circular, conversões, OCR nem relógio.", "Lite has no radial menu, conversions, OCR or clock.", "Lite no tiene menú circular, conversiones, OCR ni reloj.") }
            else { t("O Ultra baixa o motor vetorial uma única vez e confere a integridade antes de instalar.", "Ultra downloads the vector engine once and checks its integrity before installing.", "Ultra descarga el motor vectorial una sola vez y verifica su integridad antes de instalar.") });
        let x = self.cancel(l);
        if u.installed {
            let un = self.r(x + 12.0 * s, 548.0, x + 116.0, 596.0);
            let hot = self.hit(UNINSTALL, un);
            self.p.text(t("Desinstalar", "Uninstall", "Desinstalar"), un, CAPTION * 1.25, if hot { self.p.th.danger } else { self.p.th.text2 }, NORMAL, CENTER);
        }
        self.primary(r, 548.0, if u.installed { t("Atualizar Vizu", "Update Vizu", "Actualizar Vizu") } else { t("Instalar Vizu", "Install Vizu", "Instalar Vizu") });
    }

    fn working(&mut self, u: &State, l: f32, r: f32) {
        let (s, d, ultra) = (self.s, u.dl, u.edition == Edition::Ultra);
        let downloading = d.total > 0;
        self.head(102.0, l, r, if downloading { t("Baixando o motor vetorial", "Downloading the vector engine", "Descargando el motor vectorial") } else { t("Instalando o Vizu", "Installing Vizu", "Instalando Vizu") });
        self.note(146.0, l, r, if downloading { t("Acontece só na primeira vez. As atualizações reaproveitam o motor.", "This only happens once. Updates reuse the engine.", "Solo ocurre la primera vez. Las actualizaciones reutilizan el motor.") }
            else { t("Estamos preparando tudo para você.", "We're getting everything ready for you.", "Estamos preparando todo para ti.") });
        self.panel(self.r(l, 208.0, r, 352.0));
        self.ph.text(&format!("{}%", u.percent), self.r(l + 22.0, 226.0, r - 22.0, 276.0), TITLE * 1.5, self.p.th.text, BOLD, LEFT);
        let (p, text2, radius, bar) = (&self.p, self.p.th.text2, 4.8 * s, self.r(l + 22.0, 290.0, r - 22.0, 300.0));
        p.fill(bar, radius, rgba(0xFFFFFF, 0.10));
        if u.percent > 0 { let f = self.r(l + 22.0, 290.0, l + 22.0 + (r - l - 44.0) * u.percent as f32 / 100.0, 300.0); p.neon(f, radius, 1.0); p.fill(f, radius, p.th.accent); }
        let below = self.r(l + 22.0, 314.0, r - 22.0, 334.0);
        if downloading {
            let mb = |b: u64| (b + 524288) / 1048576;
            p.text(&format!("{}{}{} MB", mb(d.got), t(" MB de ", " MB of ", " MB de "), mb(d.total)), self.r(l + 22.0, 240.0, r - 22.0, 270.0), BODY, text2, NORMAL, RIGHT);
            let tenths = (d.speed / 104857.6 + 0.5) as u64; // MB/s com uma casa decimal
            p.text(&format!("{}{}{} MB/s", tenths / 10, t(",", ".", ","), tenths % 10), below, BODY, text2, NORMAL, LEFT);
            if d.total > d.got && d.speed > 1.0 {
                let sec = ((d.total - d.got) as f64 / d.speed) as u64;
                let left = if sec >= 90 { format!("{} min", sec / 60) } else { format!("{sec} s") };
                p.text(&format!("{}{left}{}", t("cerca de ", "about ", "unos "), t(" restantes", " left", " restantes")), below, BODY, text2, NORMAL, RIGHT);
            }
        } else { p.text(&u.phase, below, BODY, text2, NORMAL, LEFT); }
        let (prepare, files) = (t("Preparando a instalação", "Preparing installation", "Preparando la instalación"), t("Instalando arquivos e miniaturas", "Installing files and thumbnails", "Instalando archivos y miniaturas"));
        let (steps, now): (&[&str], usize) = if ultra {
            (&[prepare, t("Baixando o motor vetorial", "Downloading the vector engine", "Descargando el motor vectorial"), t("Conferindo a integridade", "Checking integrity", "Verificando la integridad"), files],
                if u.percent < 10 { 0 } else if downloading { 1 } else if u.percent < 65 { 2 } else { 3 })
        } else { (&[prepare, files, t("Configurando atalhos", "Setting up shortcuts", "Configurando accesos")], if u.percent < 65 { 0 } else if u.percent < 85 { 1 } else { 2 }) };
        for (i, label) in steps.iter().enumerate() {
            let y = 378.0 + i as f32 * 30.0;
            let (ic, at, round, dim) = (self.r(l, y + 4.0, l + 16.0, y + 20.0), self.r(l + 28.0, y, r, y + 24.0), Tokens::R_CONTROL * s, rgb(0xB5BAC2));
            match i.cmp(&now) {
                std::cmp::Ordering::Less => { p.icon('\u{E73E}', ic, CAPTION * 0.9, text2); p.text(label, at, BODY, text2, NORMAL, LEFT); }
                std::cmp::Ordering::Equal => {
                    p.stroke(ic, round, p.th.accent, 1.5 * s);
                    p.fill(self.r(l + 6.5, y + 10.5, l + 9.5, y + 13.5), inner_radius(Tokens::R_CONTROL, 4.0) * s, p.th.accent);
                    p.text(label, at, BODY, rgb(0xFF8A5C), SEMI_BOLD, LEFT);
                }
                std::cmp::Ordering::Greater => { p.stroke(ic, round, dim, 1.5 * s); p.text(label, at, BODY, dim, NORMAL, LEFT); }
            }
        }
        let x = self.cancel(l);
        if ultra { self.p.text(t("Se a conexão cair, o download continua de onde parou.", "If the connection drops, the download resumes where it stopped.", "Si se cae la conexión, la descarga continúa donde se detuvo."), self.r(x + 20.0 * s, 552.0, r, 592.0), CAPTION, text2, NORMAL, RIGHT); }
    }

    fn done(&mut self, u: &State, l: f32, r: f32) {
        let (s, p) = (self.s, &self.p);
        if u.success {
            let (ring, round) = (self.r(l, 121.0, l + 64.0, 185.0), Tokens::R_WINDOW * s);
            p.fill(self.r(l - 8.0 * s, 113.0, l + 108.0 * s, 193.0), round * 2.5, rgba(ORANGE, 0.14));
            p.neon(ring, round * 2.0, 1.0);
            p.fill(ring, round * 2.0, p.th.accent);
            p.feather("M20 6L9 17l-5-5", ring, round * 1.875, rgb(INK), 2.4);
            let title = t("Tudo pronto. Agora é\na sua vez de testar.", "All set. Now it's\nyour turn to try it.", "Todo listo. Ahora te toca\nprobarlo.");
            self.ph.paragraph(title, (l + 84.0) * s, 116.0 * s, (r - l - 84.0) * s, TITLE, rgb(0xFFFFFF), Para { line: 1.125, weight: BOLD, ..Default::default() });
            let tips: [Tip; 2] = [
                (t("ESPAÇO", "SPACE", "ESPACIO"), "", t("Espaço", "Space", "Espacio"), t("Escolha uma imagem ou PDF no Explorer e aperte **ESPAÇO** para abrir a prévia. **Aperte de novo para fechar.**",
                    "Pick an image or PDF in Explorer and press **SPACE** to open the preview. **Press it again to close.**", "Elige una imagen o PDF en el Explorador y pulsa **ESPACIO** para abrir la vista. **Pulsa de nuevo para cerrar.**"), 180.0),
                ("ALT", t("Segure a tecla", "Hold the key", "Mantén la tecla"), "Alt", t("com o arquivo selecionado, **escolha o formato no menu que aparece.**",
                    "with the file selected, **choose the format in the menu that appears.**", "con el archivo seleccionado, **elige el formato en el menú que aparece.**"), 72.0),
            ];
            let shown = if u.edition == Edition::Lite { 1 } else { 2 }; // o Lite não tem o menu do Alt
            for ((key, lead, title, body, cap), (y, h)) in tips.into_iter().zip([(230.0, 130.0), (376.0, 108.0)]).take(shown) {
                self.panel(self.r(l, y, r, y + h));
                let (ky, mut kx, tx) = (y + (h - 48.0) / 2.0, l + 20.0, l + 237.0);
                if !lead.is_empty() {
                    let w = p.measure(lead, CAPTION, NORMAL) / s;
                    p.text(lead, self.r(kx, ky, kx + w + 2.0, ky + 48.0), CAPTION, p.th.accent, NORMAL, LEFT);
                    kx += w + 12.0;
                }
                self.keycap(self.r(kx, ky, kx + cap, ky + 48.0), key);
                self.ph.text(title, self.r(tx, y + 20.0, r - 20.0, y + 44.0), SECTION * 1.6, p.th.text, BOLD, LEFT);
                p.paragraph(body, tx * s, (y + 46.0) * s, (r - 20.0 - tx) * s, BODY, rgb(0xE3E6EB), Para { line: 1.5, ..Default::default() });
            }
        } else {
            self.head(172.0, l, r, t("Não foi possível concluir.", "Couldn't finish installation.", "No se pudo completar."));
            p.paragraph(&u.error.chars().take(500).collect::<String>(), l * s, 228.0 * s, (r - l) * s, BODY, p.th.text2, Para::default());
        }
        self.primary(r, 528.0, if u.success { t("Começar >", "Get started >", "Comenzar >") } else { t("Fechar", "Close", "Cerrar") });
    }
}

fn draw(h: HWND, u: &mut State) {
    let Some(rt) = u.surface.begin(h) else { return };
    let (s, z) = (win::scale(h), unsafe { rt.GetSize() });
    background(&rt, z.width, z.height);
    let mode = if u.preview { ThemeMode::Classic } else { ThemeMode::from_id(reg::read_dword("Theme2", ThemeMode::Classic as u32)) };
    let body = Theme { text: rgb(0xF2F2F2), text2: rgb(0xCDD2DA), accent: rgb(ORANGE), on_accent: rgb(INK), neon: true, font: "Inter".into(), ..make_theme(mode, false) };
    let head = Theme { font: "Space Grotesk".into(), ..body.clone() };
    if let (Ok(p), Ok(ph)) = (Painter::new(&rt, &body, s), Painter::new(&rt, &head, s)) {
        let mut d = Draw { p, ph, s, hot: u.hot, hits: vec![] };
        let (l, r) = (48.0 * s, z.width / s - 48.0 * s);
        d.p.brand(l * s, 44.0 * s, 32.0 * s); // logotipo 125 x 32, como no protótipo
        let version = vizu_core::VERSION.rsplit_once('.').map_or(vizu_core::VERSION, |v| v.0);
        d.p.text(version, d.r(r - 120.0, 44.0, r, 76.0), CAPTION, body.text2, NORMAL, RIGHT);
        match u.page { Page::Choose => d.choose(u, l, r), Page::Working => d.working(u, l, r), Page::Done => d.done(u, l, r) }
        if unsafe { GetFocus() } == h {
            for (_, a) in d.hits.iter().filter(|a| a.0 == u.focus) { d.p.stroke(rect(a.left - 3.0 * s, a.top - 3.0 * s, a.right + 3.0 * s, a.bottom + 3.0 * s), 14.0 * s, body.accent, s); }
        }
        d.p.stroke(rect(0.0, 0.0, z.width, z.height), 18.0 * s, rgba(0xFFFFFF, 0.08), s);
        u.hits = d.hits;
    }
    if !u.surface.end() { win::invalidate(h); }
}

/// O que fazer com um clique ou tecla. true: fecha a janela.
fn act(h: HWND, id: i32) -> bool {
    let start = UI.with_borrow_mut(|u| match u.page {
        Page::Working => { if id == CANCEL && !u.preview { vector_bundle::cancel(true); } Some(false) }
        Page::Done => Some(id == MAIN),
        Page::Choose => match id {
            CANCEL => { u.result = Outcome::Closed; Some(true) }
            UNINSTALL => { u.result = Outcome::Uninstall; Some(true) }
            MAIN if !u.preview => {
                (u.page, u.percent, u.phase) = (Page::Working, 2, t("Preparando a instalação…", "Preparing installation…", "Preparando la instalación…").into());
                None
            }
            EDITION => { u.edition = Edition::Lite; Some(false) }
            11 => { u.edition = Edition::Standard; Some(false) }
            12 => { u.edition = Edition::Ultra; Some(false) }
            _ => Some(false),
        },
    });
    win::invalidate(h);
    if let Some(close) = start { return close; }
    vector_bundle::cancel(false); // aqui, e não na thread: um Cancelar rápido não se perde
    let (edition, wnd) = (UI.with_borrow(|u| u.edition), Target::new(h));
    std::thread::spawn(move || {
        let work = || { let _com = Com::sta(); super::install_files(edition, &mut |pct, phase, dl| { wnd.post_box(CHANGED, 0, (pct, phase.to_string(), dl)); }) };
        let r = std::panic::catch_unwind(work).unwrap_or_else(|_| Err(Error::msg(t("A instalação foi interrompida. Tente novamente.", "Installation interrupted. Please try again.", "Instalación interrumpida. Inténtalo de nuevo."))));
        if let Err(e) = &r { vizu_core::diag::log(&format!("instalação: {e}")); }
        wnd.post_box(FINISHED, 0, r.err().map(|e| e.to_string()));
    });
    false
}
/// Ordem do Tab: Instalar, Cancelar e, se já houver um Vizu, Desinstalar.
fn next_focus(u: &State, back: bool) -> i32 {
    let n = if u.installed { 3 } else { 2 };
    if u.page == Page::Done { MAIN } else { MAIN + (u.focus - MAIN + if back { n - 1 } else { 1 }) % n }
}
fn may_close() -> bool { UI.with_borrow(|u| u.page != Page::Working || u.preview) }

struct Installer;
impl Window for Installer {
    const CLASS: PCWSTR = w!("VizuInstaller");
    const ARROW: bool = true;
    const ICON: bool = true;
    fn message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let under = |p: POINT| UI.with_borrow(|u| u.hits.iter().rev().find(|a| hit(&a.1, p)).map_or(0, |a| a.0));
        let hot = |id: i32| if UI.with_borrow_mut(|u| std::mem::replace(&mut u.hot, id)) != id { win::invalidate(h); };
        let close = |yes: bool| if yes { unsafe { let _ = DestroyWindow(h); } };
        match msg {
            WM_PAINT => return win::paint(h, || UI.with_borrow_mut(|u| draw(h, u))),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SIZE => UI.with_borrow(|u| u.surface.resize(win::lo(lp.0), win::hi(lp.0))),
            WM_DPICHANGED => unsafe { let r = *(lp.0 as *const RECT); let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER); },
            WM_NCHITTEST => { // o topo arrasta a janela
                let mut p = win::point(lp);
                unsafe { let _ = ScreenToClient(h, &mut p); }
                return Some(LRESULT(if (p.y as f32) < 90.0 * win::scale(h) { HTCAPTION } else { HTCLIENT } as isize));
            }
            WM_MOUSEMOVE => {
                hot(under(win::point(lp)));
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
            }
            WM_MOUSELEAVE => hot(0),
            WM_SETCURSOR if win::lo(lp.0) == HTCLIENT => { win::set_cursor(if UI.with_borrow(|u| u.hot) != 0 { IDC_HAND } else { IDC_ARROW }); return Some(LRESULT(1)); }
            WM_LBUTTONUP => { let id = under(win::point(lp)); if id != 0 { UI.with_borrow_mut(|u| u.focus = id); close(act(h, id)); } }
            WM_KEYDOWN => {
                let (key, page) = (VIRTUAL_KEY(wp.0 as u16), UI.with_borrow(|u| u.page));
                match key {
                    VK_TAB => { let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0; UI.with_borrow_mut(|u| u.focus = next_focus(u, back)); win::invalidate(h); }
                    VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if page == Page::Choose => {
                        let step = if key == VK_LEFT || key == VK_UP { 2 } else { 1 };
                        let id = UI.with_borrow(|u| (u.edition as i32 + step) % 3);
                        act(h, EDITION + id);
                    }
                    VK_SPACE => close(act(h, UI.with_borrow(|u| u.focus))),
                    VK_RETURN => close(act(h, MAIN)),
                    VK_ESCAPE => close(may_close()),
                    _ => return None,
                }
            }
            CHANGED => if let Some(b) = unsafe { take_box::<(u32, String, Progress)>(lp) } { UI.with_borrow_mut(|u| (u.percent, u.phase, u.dl) = *b); win::invalidate(h); },
            FINISHED => if let Some(e) = unsafe { take_box::<Option<String>>(lp) } {
                UI.with_borrow_mut(|u| {
                    (u.page, u.success, u.focus) = (Page::Done, e.is_none(), MAIN);
                    u.result = if u.success { Outcome::Installed } else { Outcome::Failed };
                    u.error = e.unwrap_or_default();
                });
                win::invalidate(h);
            },
            WM_CLOSE => close(may_close()),
            WM_DESTROY => unsafe { PostQuitMessage(0) },
            _ => return None,
        }
        win::HANDLED
    }
}

/// Abre a janela e espera ela fechar.
pub fn show(state: State) -> Res<Outcome> {
    UI.set(state);
    let area = win::monitor_info(unsafe { MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST) }).rcWork;
    let at = |s: f32| { let (w, h) = ((700.0 * s) as i32, (640.0 * s) as i32); Place::new((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2, w, h) };
    let s = unsafe { GetDpiForSystem() } as f32 / 96.0;
    let h = win::create::<Installer>(WS_EX_APPWINDOW, "Vizu — Instalação", WS_POPUP | WS_MINIMIZEBOX, at(s), None)?;
    unsafe {
        if (win::scale(h) - s).abs() > 0.01 { let p = at(win::scale(h)); let _ = SetWindowPos(h, None, p.x, p.y, p.w, p.h, SWP_NOZORDER); } // monitor com outra escala
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = ShowWindow(h, SW_SHOW);
        let _ = UpdateWindow(h);
        let _ = SetFocus(Some(h));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
    Ok(UI.take().result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn teclado_e_paginas() {
        let mut u = State::default();
        let order = |u: &mut State, back| (0..4).map(|_| { u.focus = next_focus(u, back); u.focus }).collect::<Vec<_>>();
        assert_eq!(order(&mut u, false), [3, 2, 3, 2]);
        u.installed = true;
        assert_eq!(order(&mut u, false), [3, 4, 2, 3]);
        assert_eq!(order(&mut u, true), [2, 4, 3, 2]);
        let h = HWND::default();
        UI.set(State { preview: true, ..Default::default() });
        assert!(!act(h, 12) && UI.with_borrow(|u| u.edition) == Edition::Ultra);
        assert!(!act(h, MAIN) && may_close()); // as prévias nunca instalam
        assert!(act(h, UNINSTALL) && UI.with_borrow(|u| u.result) == Outcome::Uninstall);
        UI.set(State { page: Page::Working, ..Default::default() });
        assert!(!act(h, MAIN) && !may_close() && !act(h, CANCEL) && vector_bundle::cancelled());
        vector_bundle::cancel(false);
        UI.set(State { page: Page::Done, ..Default::default() });
        assert!(act(h, MAIN) && may_close());
    }
}

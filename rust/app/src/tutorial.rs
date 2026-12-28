// tutorial.rs - tutorial de boas-vindas: 8 telas sobre a tela inteira, sempre no tema Vizu Classic (Tutorial.inc.h).
// Pular ou concluir grava REVISION: o tutorial só volta sozinho quando ela subir (função nova). Configurações › "Clique para ver o tutorial" abre de novo.
use crate::{app, radial, settings, theme, wallcal, win::{self, Place, Window, HANDLED}};
use std::cell::RefCell;
use vizu_core::{canvas::Canvas, config::{self, lite}, dib::Dib, error::Res, i18n::{current, month_name, t, Lang}, reg::{read_dword, write_dword}, svg,
    ui::{hit, rect, rgb, rgba, target_props, Align, Color, Painter, Rect, Weight, BOLD, CENTER, LEFT, MEDIUM, NORMAL, RIGHT, SEMI_BOLD}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, DirectWrite::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};
use windows_numerics::Vector2;

const REVISION: u32 = 2; // suba quando houver função nova para mostrar
const STEPS: usize = 8;
const PREV: i32 = 1;
const NEXT: i32 = 2;
const TRY: i32 = 3;
const DONE: i32 = 4;
const SKIP: i32 = 5;
const DOT0: i32 = 20;

struct Slide { kicker: &'static str, title: &'static str, steps: [&'static str; 3], tip: &'static str }
// Texto com destaque: *laranja*, #branco#, ^amarelo^ e ~vermelho~, em negrito. O espaço fixo (\u{A0}) evita palavra sozinha na linha.
const PT: [Slide; STEPS] = [
    Slide { kicker: "VER", title: "Espaço pra ver", steps: [
        "Selecione uma imagem, PSD ou PDF no *Explorer*.",
        "Aperte a *barra de ESPAÇO*: a prévia abre na hora.",
        "Use as *setas* para trocar de arquivo. *Espaço* de novo fecha."],
        tip: "Passe o mouse na imagem para ver o #HEX# de qualquer cor. Clique para copiar." },
    Slide { kicker: "CONVERTER", title: "Alt pra resolver", steps: [
        "Selecione *um ou mais arquivos*.",
        "Segure *ALT*: o menu circular aparece em volta do mouse.",
        "Escolha o *formato*. O arquivo novo fica *ao lado do original*."],
        tip: "Gire a #roda do mouse# para trocar de lado: Ferramentas, PDF e Extras." },
    Slide { kicker: "TEMPO", title: "Seu tempo à vista", steps: [
        "O *Mini-relógio* fica na área de trabalho ou na barra de tarefas.",
        "O *triângulo* abre a Agenda e avisa 10 e 5 minutos antes.",
        "Os botões ligam o *Foco*, o *Roubo de tempo*, a Limpeza e o OCR. Atalhos do teclado: *Configurações › Teclado*."],
        tip: "Alguém parou na sua mesa? Clique na #caveira# e veja no fim do dia quanto tempo perdeu." },
    Slide { kicker: "LER TEXTO", title: "Copie qualquer texto", steps: [
        "Aperte *Ctrl + Alt + T* em qualquer lugar.",
        "Arraste sobre a imagem, o PDF, o vídeo ou o site.",
        "O texto vai *direto para a área de transferência*."],
        tip: "Traduza com um clique. O botão #A/a# troca tudo para CAIXA ALTA." },
    Slide { kicker: "GRAVAR TELA", title: "Grave a sua tela", steps: [
        "Clique na *bolinha vermelha* do relógio ou aperte *Ctrl + Alt + R*.",
        "A barra aparece no topo. Clique em *Gravar*, pause quando quiser.",
        "Em *Parar*, o vídeo MP4 vai para a pasta *Vídeos*."],
        tip: "A barra nunca aparece no vídeo. Marque #Esconder# para tirar também o cursor e o menu Iniciar." },
    Slide { kicker: "LIMPEZA", title: "Espaço de volta", steps: [
        "Clique com o botão direito no *fundo de uma pasta* ou use a bandeja.",
        "O Vizu acha *temporários e caches* do Windows, navegadores e Adobe.",
        "Marque o que quer e clique em *Limpar*."],
        tip: "Arquivos de trabalho #(PSD, AI, INDD, PDF)# e o que está em uso nunca saem." },
    Slide { kicker: "MONITOR", title: "De olho no PC", steps: [
        "O widget de *desempenho* avisa quando o PC fica lento e mostra o que está pesando.",
        "O widget de *uso de IA* mostra os limites do Claude e do ChatGPT na borda da tela.",
        "Adicione os dois em *Configurações › Widgets*. A ilha fica em *Configurações › Ilha*."],
        tip: "O anel fica\u{A0}^amarelo^ em 75% e\u{A0}~vermelho~ em\u{A0}90%." },
    Slide { kicker: "EXPERIMENTE", title: "WallEngine", steps: [
        "Um *relógio gigante* acima do seu papel de parede.",
        "A *chuva digital* passando atrás de tudo.",
        "Um *calendário de vidro* no canto, pronto para a Agenda."],
        tip: "Use os três juntos e ajuste cada um em #Configurações › WallEngine#." },
];
const EN: [Slide; STEPS] = [
    Slide { kicker: "VIEW", title: "Space to see", steps: [
        "Select an image, PSD or PDF in *Explorer*.",
        "Press the *SPACE BAR*: the preview opens instantly.",
        "Use the *arrows* to switch files. *Space* again closes."],
        tip: "Hover the image to see the #HEX# of any color. Click to copy." },
    Slide { kicker: "CONVERT", title: "Alt to get it done", steps: [
        "Select *one or more files*.",
        "Hold *ALT*: the radial menu appears around the mouse.",
        "Pick the *format*. The new file lands *next to the original*."],
        tip: "Turn the #mouse wheel# to switch sides: Tools, PDF and Extras." },
    Slide { kicker: "TIME", title: "Your time in sight", steps: [
        "The *Mini clock* sits on the desktop or the taskbar.",
        "The *triangle* opens the Agenda and warns 10 and 5 minutes before.",
        "The buttons turn on *Focus*, *Time thief*, Cleanup and OCR. Keyboard shortcuts: *Settings › Keyboard*."],
        tip: "Someone stopped by your desk? Click the #skull# and see at the end of the day how much time you lost." },
    Slide { kicker: "READ TEXT", title: "Copy any text", steps: [
        "Press *Ctrl + Alt + T* anywhere.",
        "Drag over the image, PDF, video or site.",
        "The text goes *straight to the clipboard*."],
        tip: "Translate in one click. The #A/a# button turns it all UPPERCASE." },
    Slide { kicker: "RECORD SCREEN", title: "Record your screen", steps: [
        "Click the clock's *red dot* or press *Ctrl + Alt + R*.",
        "The bar appears at the top. Click *Record*, pause whenever you like.",
        "On *Stop*, the MP4 goes to your *Videos* folder."],
        tip: "The bar never shows in the video. Tick #Hide# to also leave out the cursor and the Start menu." },
    Slide { kicker: "CLEANUP", title: "Space back", steps: [
        "Right-click the *background of a folder* or use the tray.",
        "Vizu finds *temp files and caches* from Windows, browsers and Adobe.",
        "Tick what you want and click *Clean*."],
        tip: "Work files #(PSD, AI, INDD, PDF)# and anything in use never leave." },
    Slide { kicker: "MONITOR", title: "An eye on your PC", steps: [
        "The *performance* widget warns when the PC gets slow and shows what is heavy.",
        "The *AI usage* widget shows Claude and ChatGPT limits at the screen's edge.",
        "Add both in *Settings › Widgets*. The island is in *Settings › Island*."],
        tip: "The ring turns\u{A0}^yellow^ at 75% and\u{A0}~red~ at\u{A0}90%." },
    Slide { kicker: "TRY IT", title: "WallEngine", steps: [
        "A *giant clock* on your wallpaper.",
        "The *digital rain* running behind everything.",
        "A *glass calendar* in the corner, ready for the Agenda."],
        tip: "Use all three together and tune each one in #Settings › WallEngine#." },
];

fn slides() -> &'static [Slide; STEPS] { if current() == Lang::En { &EN } else { &PT } } // espanhol usa o texto em português até ter tradução

#[derive(Default)]
struct State { wnd: Option<HWND>, step: usize, hot: i32, hits: Vec<(i32, Rect)>, ring: Option<(f32, Dib)> }
thread_local! { static ME: RefCell<State> = RefCell::default(); }
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R { ME.with_borrow_mut(f) }

/// Tira as marcas: (texto, trechos em UTF-16 e a marca de cada um).
fn marked(src: &str) -> (Vec<u16>, Vec<(DWRITE_TEXT_RANGE, char)>) {
    let (mut out, mut ranges, mut open): (Vec<u16>, _, Option<(char, u32)>) = (vec![], vec![], None);
    for c in src.chars() {
        if !matches!(c, '*' | '#' | '^' | '~') { out.extend(c.encode_utf16(&mut [0; 2]).iter()); continue; }
        let at = out.len() as u32;
        match open {
            Some((m, start)) if m == c => { ranges.push((DWRITE_TEXT_RANGE { startPosition: start, length: at - start }, c)); open = None; }
            None => open = Some((c, at)),
            _ => {}
        }
    }
    (out, ranges)
}

/// Folha de 1280×720 escalada para o monitor: todas as medidas abaixo são dela.
struct Sheet<'a> { p: Painter<'a>, k: f32, ox: f32, oy: f32, hot: i32, hits: Vec<(i32, Rect)> }
type Box4 = [f32; 4]; // x, y, largura e altura
impl Sheet<'_> {
    fn r(&self, [x, y, w, h]: Box4) -> Rect { rect(self.ox + x * self.k, self.oy + y * self.k, self.ox + (x + w) * self.k, self.oy + (y + h) * self.k) }
    fn fill(&self, b: Box4, rad: f32, c: u32) { self.fill_a(b, rad, c, 1.0) }
    fn fill_a(&self, b: Box4, rad: f32, c: u32, a: f32) { self.p.fill(self.r(b), rad * self.k, rgba(c, a)) }
    fn line(&self, b: Box4, rad: f32, c: u32, a: f32, sw: f32) { self.p.stroke(self.r(b), rad * self.k, rgba(c, a), sw * self.k) }
    fn grad(&self, b: Box4, rad: f32, deg: f32, st: &[(f32, Color)]) { let r = self.r(b); if let Some(g) = self.p.gradient(&r, deg, st) { self.p.fill_brush(&r, rad * self.k, &g); } }
    fn text(&self, s: &str, b: Box4, size: f32, c: u32, w: Weight, al: Align) { self.text_in(s, b, size, c, w, al, None, 1.0) }
    #[allow(clippy::too_many_arguments)]
    fn text_in(&self, s: &str, b: Box4, size: f32, c: u32, w: Weight, al: Align, font: Option<&str>, a: f32) {
        let (Ok(f), Some(br)) = (self.p.format(size, w, al, font, false), self.p.brush(rgba(c, a))) else { return };
        let z: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.p.rt.DrawText(&z, &f, &self.r(b), &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) }
    }
    fn width(&self, s: &str, size: f32, w: Weight) -> f32 { self.p.measure(s, size, w) / self.k }
    fn hit(&mut self, id: i32, b: Box4) -> bool { let r = self.r(b); self.hits.push((id, r)); self.hot == id }
    /// Tecla: borda laranja, brilho e a "tampa" de dentro.
    fn key(&self, [x, y, w, h]: Box4, s: &str, size: f32) {
        let cap = [x + 5.0, y + 4.0, w - 10.0, h - 15.0];
        self.line([x - 2.0, y - 2.0, w + 4.0, h + 4.0], 12.0, 0xFF6633, 0.18, 4.0);
        self.line([x, y, w, h], 10.0, 0xFF6633, 1.0, 1.5);
        self.line(cap, 7.0, 0xFF6633, 1.0, 1.5);
        self.text_in(s, cap, size, 0xFF6633, BOLD, CENTER, Some("Space Grotesk"), 1.0);
    }
    fn icon(&self, name: &str, x: f32, y: f32, size: f32, a: f32) { self.p.filled_icon(name, self.r([x, y, size, size]), size * self.k, rgba(0xFFFFFF, a)) }
    fn feather(&self, d: &str, b: Box4, size: f32, c: Color) { self.p.feather(d, self.r(b), size * self.k, c, 2.0) }
    fn shadow(&self, b: Box4, rad: f32) { self.p.shadow(self.r(b), rad * self.k) }
    fn clock_pill(&self, x: f32, y: f32) { let b = [x, y, 500.0, 76.0]; self.fill(b, 26.0, 0x4A4F57); self.line(b, 26.0, 0x5C6472, 1.0, 1.0); }
    /// Parágrafo com os destaques.
    fn rich(&self, src: &str, x: f32, y: f32, w: f32, size: f32, c: u32, line: f32) {
        let ((s, ranges), k) = (marked(src), self.k);
        let draw = || -> windows::core::Result<()> { unsafe {
            let f = self.p.format(size, NORMAL, LEFT, None, true)?;
            f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line * k, line * k * 0.8)?;
            let l = self.p.dw.CreateTextLayout(&s, &f, w * k, 10000.0)?;
            for (r, m) in ranges {
                l.SetFontWeight(BOLD, r)?;
                if let Some(b) = self.p.brush(rgb(match m { '*' => 0xFF6633, '#' => 0xFFFFFF, '^' => 0xFFB020, _ => 0xFF4D3D })) { l.SetDrawingEffect(&b, r)?; }
            }
            if let Some(b) = self.p.brush(rgb(c)) { self.p.rt.DrawTextLayout(Vector2 { X: self.ox + x * k, Y: self.oy + y * k }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE); }
            Ok(())
        } };
        let _ = draw();
    }
    /// Anel de progresso da IA (42%, 78%).
    fn ring(&self, cx: f32, cy: f32, value: i32, c: u32) {
        let (k, r, x, y) = (self.k, 20.0 * self.k, self.ox + cx * self.k, self.oy + cy * self.k);
        self.p.circle(x, y, 17.0 * k, rgba(0xFFFFFF, 0.07));
        let draw = || -> windows::core::Result<()> { unsafe {
            if let Some(b) = self.p.brush(rgba(0xFFFFFF, 0.12)) { self.p.rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r }, &b, 3.0 * k, None); }
            let (f, a) = (self.p.rt.GetFactory()?, value as f32 / 100.0 * 6.2831853);
            let g = f.CreatePathGeometry()?;
            let s = g.Open()?;
            s.BeginFigure(Vector2 { X: x, Y: y - r }, D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT { point: Vector2 { X: x + r * a.sin(), Y: y - r * a.cos() }, size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if a > 3.14159 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            s.Close()?;
            let st = f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_FLAT, lineJoin: D2D1_LINE_JOIN_MITER, miterLimit: 10.0, ..Default::default() }, None)?;
            if let Some(b) = self.p.brush(rgb(c)) { self.p.rt.DrawGeometry(&g, &b, 3.0 * k, &st); }
            Ok(())
        } };
        let _ = draw();
    }
    fn image(&self, d: &Dib, b: Box4) {
        let prop = D2D1_BITMAP_PROPERTIES { pixelFormat: target_props(D2D1_RENDER_TARGET_TYPE_DEFAULT).pixelFormat, dpiX: 96.0, dpiY: 96.0 };
        unsafe {
            if let Ok(bm) = self.p.rt.CreateBitmap(D2D_SIZE_U { width: d.w, height: d.ht }, Some(d.pixels().as_ptr() as _), d.stride() as u32, &prop) {
                self.p.rt.DrawBitmap(&bm, Some(&self.r(b)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
        }
    }

    // ---------- a ilustração de cada tela ----------
    fn see(&self) {
        let photo = [(0.0, rgb(0xFFB27A)), (1.0, rgb(0xC2452A))];
        self.fill([700.0, 150.0, 150.0, 118.0], 8.0, 0x2E333B); self.line([700.0, 150.0, 150.0, 118.0], 8.0, 0xFF6633, 1.0, 2.0);
        self.grad([710.0, 160.0, 130.0, 74.0], 4.0, 135.0, &photo);
        self.text("campanha_verao.psd", [710.0, 240.0, 134.0, 18.0], 11.0, 0xFFFFFF, NORMAL, LEFT);
        self.key([700.0, 330.0, 220.0, 60.0], t("ESPAÇO", "SPACE", "ESPACIO"), 18.0);
        self.feather("M4 20h78M70 8l12 12-12 12", [870.0, 200.0, 90.0, 40.0], 24.0, rgb(0xBCC2CC));
        self.shadow([970.0, 120.0, 250.0, 330.0], 12.0);
        self.fill([970.0, 120.0, 250.0, 330.0], 12.0, 0x2E333B);
        self.text("campanha_verao.psd", [970.0, 120.0, 250.0, 28.0], 10.0, 0xFFFFFF, NORMAL, CENTER);
        self.grad([980.0, 148.0, 230.0, 230.0], 6.0, 135.0, &photo);
        let mut x = 980.0;
        for c in ["4000 × 2500 px", "300 dpi", "CMYK"] {
            let b = [x, 390.0, self.width(c, 9.0, NORMAL) + 12.0, 16.0];
            self.fill(b, 4.0, 0x23272E);
            self.text(c, b, 9.0, 0xFFFFFF, NORMAL, CENTER);
            x += b[2] + 4.0;
        }
    }
    fn solve(&self, ring: Option<&Dib>) {
        if let Some(d) = ring { self.image(d, [740.0, 70.0, 400.0, 400.0]); } // o anel de verdade, com um PSD selecionado
        let hold = t("Segure", "Hold", "Mantén");
        let sw = self.width(hold, 14.0, NORMAL);
        let x = 940.0 - (sw + 14.0 + 96.0) / 2.0;
        self.text(hold, [x, 478.0, sw + 4.0, 60.0], 14.0, 0xBCC2CC, NORMAL, LEFT);
        self.key([x + sw + 14.0, 478.0, 96.0, 60.0], "ALT", 18.0);
    }
    fn time(&self) {
        self.clock_pill(700.0, 170.0);
        self.feather("M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0zM12 9v4M12 17h.01", [714.0, 197.0, 22.0, 22.0], 22.0, rgb(0xBCC2CC));
        self.text_in("14:32", [752.0, 170.0, 160.0, 76.0], 42.0, 0xFFFFFF, SEMI_BOLD, LEFT, Some("Bahnschrift"), 1.0);
        for (i, c) in ["skull", "timer", "chat-ai", "broom", "scan-text"].into_iter().enumerate() {
            let x = 920.0 + i as f32 * 48.0;
            self.fill_a([x, 188.0, 40.0, 40.0], 20.0, 0x23272E, 0.55);
            self.icon(c, x + 9.0, 197.0, 22.0, 0.55);
        }
        for (n, (a, b)) in [("Agenda", "triângulo"), ("Roubo de tempo", "caveira"), ("Foco", "Pomodoro"), ("ChatGPT", "ou outro site"), ("Limpeza", "vassoura"), ("Ler texto", "OCR")].into_iter().enumerate() {
            let (x, y) = (700.0 + (n % 3) as f32 * 172.0, 300.0 + (n / 3) as f32 * 70.0);
            self.fill([x, y, 2.0, 52.0], 0.0, 0xFF6633);
            self.text(a, [x + 12.0, y + 6.0, 150.0, 20.0], 13.0, 0xFFFFFF, SEMI_BOLD, LEFT);
            self.text(b, [x + 12.0, y + 27.0, 150.0, 18.0], 12.0, 0xBCC2CC, NORMAL, LEFT);
        }
    }
    fn read_text(&self) {
        self.key([720.0, 120.0, 84.0, 56.0], "CTRL", 15.0); self.text("+", [804.0, 120.0, 32.0, 56.0], 22.0, 0xBCC2CC, NORMAL, CENTER);
        self.key([836.0, 120.0, 84.0, 56.0], "ALT", 15.0); self.text("+", [920.0, 120.0, 32.0, 56.0], 22.0, 0xBCC2CC, NORMAL, CENTER);
        self.key([952.0, 120.0, 64.0, 56.0], "T", 15.0);
        self.grad([720.0, 220.0, 480.0, 120.0], 8.0, 135.0, &[(0.0, rgb(0xC9CED6)), (1.0, rgb(0x8A919E))]);
        self.text("Summer collection", [744.0, 244.0, 400.0, 36.0], 28.0, 0x141413, SEMI_BOLD, LEFT);
        self.text("New arrivals every week", [744.0, 286.0, 400.0, 22.0], 15.0, 0x23272E, NORMAL, LEFT);
        self.line([736.0, 240.0, 290.0, 84.0], 0.0, 0xFF6633, 1.0, 2.0);
        self.fill([736.0, 222.0, 66.0, 18.0], 0.0, 0xFF6633); self.text("290 × 84", [736.0, 222.0, 66.0, 18.0], 11.0, 0x000000, NORMAL, CENTER);
        self.fill([880.0, 366.0, 320.0, 150.0], 12.0, 0x4A4F57); self.line([880.0, 366.0, 320.0, 150.0], 12.0, 0x5C6472, 1.0, 1.0);
        self.text(t("✓ Copiado · inglês detectado", "✓ Copied · English detected", "✓ Copiado · inglés detectado"), [894.0, 380.0, 290.0, 16.0], 11.0, 0x30D158, SEMI_BOLD, LEFT);
        self.fill([894.0, 404.0, 292.0, 40.0], 10.0, 0x23272E); self.text("Summer collection — new arrivals every week.", [904.0, 404.0, 280.0, 40.0], 13.0, 0xFFFFFF, NORMAL, LEFT);
        self.text(t("Traduzir:", "Translate:", "Traducir:"), [894.0, 454.0, 70.0, 28.0], 12.0, 0xBCC2CC, NORMAL, LEFT);
        self.fill([960.0, 454.0, 40.0, 28.0], 6.0, 0xFF6633); self.text("PT", [960.0, 454.0, 40.0, 28.0], 11.0, 0x000000, BOLD, CENTER);
        for (x, s) in [(1006.0, "ES"), (1146.0, "A/a")] { let b = [x, 454.0, 40.0, 28.0]; self.line(b, 6.0, 0xFFFFFF, 0.16, 1.0); self.text(s, b, 11.0, 0xFFFFFF, BOLD, CENTER); }
    }
    fn record(&self) {
        self.clock_pill(700.0, 120.0);
        self.text_in("14:32", [716.0, 120.0, 160.0, 76.0], 34.0, 0xFFFFFF, SEMI_BOLD, LEFT, Some("Bahnschrift"), 1.0);
        for x in [1050.0, 1098.0, 1146.0] { self.fill_a([x, 138.0, 40.0, 40.0], 20.0, 0x23272E, 0.55); }
        self.line([1145.0, 137.0, 42.0, 42.0], 21.0, 0xFF6633, 1.0, 2.0); self.fill([1159.0, 151.0, 14.0, 14.0], 7.0, 0xFF3B30);
        self.shadow([700.0, 230.0, 520.0, 52.0], 26.0);
        self.fill([700.0, 230.0, 520.0, 52.0], 26.0, 0x4A4F57); self.line([700.0, 230.0, 520.0, 52.0], 26.0, 0xFF3B30, 0.85, 1.2);
        self.fill_a([710.0, 238.0, 84.0, 36.0], 18.0, 0xFFFFFF, 0.05); self.fill_a([720.0, 250.0, 12.0, 12.0], 6.0, 0xBCC2CC, 0.45);
        self.text_in(t("Gravar", "Record", "Grabar"), [738.0, 238.0, 54.0, 36.0], 13.0, 0xBCC2CC, MEDIUM, LEFT, None, 0.45);
        for (x, w, s) in [(802.0, 68.0, t("Pausar", "Pause", "Pausar")), (878.0, 60.0, t("Parar", "Stop", "Detener"))] { let b = [x, 238.0, w, 36.0]; self.fill_a(b, 18.0, 0xFFFFFF, 0.05); self.text(s, b, 13.0, 0xFFFFFF, MEDIUM, CENTER); }
        self.fill([948.0, 252.0, 8.0, 8.0], 4.0, 0xFF3B30); self.text("00:03:42", [964.0, 238.0, 100.0, 36.0], 15.0, 0xFFFFFF, SEMI_BOLD, LEFT);
        self.grad([700.0, 310.0, 520.0, 200.0], 10.0, 135.0, &[(0.0, rgb(0xC9CED6)), (1.0, rgb(0x4A4F57))]);
        self.fill_a([720.0, 330.0, 72.0, 72.0], 12.0, 0x000000, 0.35);
        if let Ok(g) = unsafe { self.p.rt.GetFactory() }.and_then(|f| svg::geometry(&f, "M8 5v14l11-7z", 30.0 * self.k / 24.0, self.ox + 741.0 * self.k, self.oy + 351.0 * self.k, true)) { self.p.fill_geometry(&g, rgb(0xFFFFFF)); } // não há "play" entre os ícones cheios
        self.text("Vizu Gravação 2026-11-28 14-32-05.mp4", [810.0, 340.0, 400.0, 20.0], 15.0, 0x141413, SEMI_BOLD, LEFT);
        self.text(t("Vídeos", "Videos", "Vídeos"), [810.0, 364.0, 200.0, 18.0], 13.0, 0x23272E, NORMAL, LEFT);
    }
    fn clean(&self) {
        let display = |s: &str, b, size| self.text_in(s, b, size, 0xFFFFFF, BOLD, LEFT, Some("Space Grotesk"), 1.0);
        self.fill([720.0, 130.0, 480.0, 400.0], 12.0, 0x2E333B);
        display(t("Limpeza", "Cleanup", "Limpieza"), [740.0, 150.0, 300.0, 24.0], 18.0);
        self.fill([740.0, 188.0, 440.0, 72.0], 12.0, 0x3A3F47);
        self.text(t("Pronto para liberar", "Ready to free", "Listo para liberar"), [756.0, 200.0, 200.0, 16.0], 12.0, 0xBCC2CC, NORMAL, LEFT);
        display("11,7 GB", [756.0, 216.0, 200.0, 34.0], 26.0);
        let b = [1050.0, 207.0, 114.0, 34.0];
        self.fill(b, 10.0, 0xFF6633); self.text(t("Limpar 11,7 GB", "Clean 11.7 GB", "Limpiar 11,7 GB"), b, 13.0, 0x000000, SEMI_BOLD, CENTER);
        for (n, (name, size)) in [(t("Sistema", "System", "Sistema"), "3,8 GB"), (t("Navegadores", "Browsers", "Navegadores"), "2,1 GB"), ("Adobe", "4,6 GB"), (t("Mensageiros", "Messengers", "Mensajería"), "1,2 GB"), (t("Outros", "Other", "Otros"), "700 MB")].into_iter().enumerate() {
            let y = 268.0 + n as f32 * 43.0;
            let b = [748.0, y + 12.0, 18.0, 18.0];
            if n < 4 { self.fill(b, 9.0, 0xFF6633); self.text("✓", b, 11.0, 0x000000, BOLD, CENTER); } else { self.line(b, 9.0, 0xB5BAC2, 1.0, 1.5); }
            self.text(name, [778.0, y + 8.0, 300.0, 26.0], 13.0, 0xFFFFFF, NORMAL, LEFT);
            self.text(size, [1080.0, y + 8.0, 96.0, 26.0], 12.0, 0xBCC2CC, NORMAL, RIGHT);
            self.fill([744.0, y + 41.0, 432.0, 1.0], 0.0, 0x4A4F57);
        }
        self.text(t("PSD, AI, INDD e PDF nunca saem.", "PSD, AI, INDD and PDF never leave.", "PSD, AI, INDD y PDF nunca salen."), [740.0, 492.0, 400.0, 18.0], 12.0, 0xBCC2CC, NORMAL, LEFT);
    }
    fn monitor(&self) {
        self.fill([720.0, 150.0, 330.0, 270.0], 14.0, 0x353A42); self.line([720.0, 150.0, 330.0, 270.0], 14.0, 0xFF6633, 1.0, 1.5);
        self.text_in(t("O PC está lento", "The PC is slow", "El PC está lento"), [738.0, 168.0, 290.0, 24.0], 18.0, 0xFFFFFF, BOLD, LEFT, Some("Space Grotesk"), 1.0);
        self.text(t("A memória está quase cheia.", "Memory is almost full.", "La memoria está casi llena."), [738.0, 194.0, 290.0, 16.0], 12.0, 0xBCC2CC, NORMAL, LEFT);
        for (n, (name, v)) in [("CPU", 34), (t("Memória", "Memory", "Memoria"), 91), (t("Disco", "Disk", "Disco"), 8)].into_iter().enumerate() {
            let y = 222.0 + n as f32 * 38.0;
            self.text(name, [738.0, y, 200.0, 18.0], 13.0, 0xFFFFFF, NORMAL, LEFT);
            self.text(&format!("{v}%"), [940.0, y, 92.0, 18.0], 13.0, 0xFFFFFF, NORMAL, RIGHT);
            self.fill([738.0, y + 22.0, 294.0, 6.0], 3.0, 0x2A2F36); self.fill([738.0, y + 22.0, 294.0 * v as f32 / 100.0, 6.0], 3.0, if n == 1 { 0xFF6633 } else { 0x8A919C });
        }
        self.text(t("O QUE ESTÁ PESANDO", "WHAT IS HEAVY", "LO QUE PESA"), [738.0, 340.0, 290.0, 16.0], 12.0, 0xBCC2CC, SEMI_BOLD, LEFT);
        self.text("Adobe Photoshop", [738.0, 362.0, 200.0, 18.0], 13.0, 0xFFFFFF, NORMAL, LEFT);
        self.text("6,2 GB", [940.0, 362.0, 92.0, 18.0], 12.0, 0xBCC2CC, NORMAL, RIGHT);
        self.text(t("Desempenho", "Performance", "Rendimiento"), [720.0, 430.0, 330.0, 18.0], 12.0, 0xBCC2CC, NORMAL, CENTER);
        self.fill_a([1110.0, 170.0, 90.0, 178.0], 14.0, 0x0E0E10, 0.97); self.line([1110.0, 170.0, 90.0, 178.0], 14.0, 0xFFFFFF, 0.10, 1.0);
        for (v, c, y) in [(42, 0x2BD97C, 206.0), (78, 0xFFB020, 290.0)] { self.ring(1148.0, y, v, c); self.text(&format!("{v}%"), [1110.0, y + 26.0, 76.0, 16.0], 12.0, 0xFFFFFF, BOLD, CENTER); }
        self.text("Claude · ChatGPT", [1090.0, 358.0, 130.0, 16.0], 12.0, 0xBCC2CC, NORMAL, CENTER);
    }
    /// Papel de parede, relógio, chuva e calendário de vidro, na ordem das camadas.
    fn wall(&self) {
        let desk = [700.0, 110.0, 520.0, 320.0];
        self.shadow(desk, 12.0);
        self.grad(desk, 12.0, 135.0, &[(0.0, rgb(0x5B6F8C)), (0.45, rgb(0x2B3A52)), (1.0, rgb(0x121822))]);
        self.text_in("14:32", desk, 120.0, 0xFF6633, SEMI_BOLD, CENTER, None, 0.55);
        for i in 0..14 {
            let r = self.r([720.0 + i as f32 * 23.0, (110 + (i * 53) % 220) as f32, 2.0, (40 + (i * 17) % 50) as f32]);
            if let Some(b) = self.p.gradient(&r, 180.0, &[(0.0, rgba(0xFF6633, 0.0)), (1.0, rgba(0xFF6633, 0.55))]) { unsafe { self.p.rt.FillRectangle(&r, &b); } }
        }
        let cal = [1038.0, 128.0, 164.0, 150.0];
        self.fill_a(cal, 12.0, 0x0A0C10, 0.38);
        self.grad(cal, 12.0, 160.0, &[(0.0, rgba(0xFFFFFF, 0.10)), (1.0, rgba(0xFFFFFF, 0.02))]);
        self.line(cal, 12.0, 0xFFFFFF, 0.12, 1.0); self.fill_a([1050.0, 128.0, 140.0, 1.0], 0.0, 0xFFFFFF, 0.35);
        let month = month_name(11);
        self.text(&format!("{}{} 2026", month[..1].to_uppercase(), &month[1..]), [1048.0, 136.0, 150.0, 16.0], 11.0, 0xFFFFFF, MEDIUM, LEFT);
        let cw = 144.0 / 7.0;
        for d in 0..7 { self.text_in(&wallcal::week_letter(d).to_string(), [1048.0 + d as f32 * cw, 158.0, cw, 12.0], 8.0, 0xFFFFFF, NORMAL, CENTER, None, 0.45); }
        for n in 1..=28 {
            let (x, y, today) = (1048.0 + ((n - 1) % 7) as f32 * cw, 174.0 + ((n - 1) / 7) as f32 * 15.0, n == 27);
            if today { self.fill([x + 2.0, y - 1.0, cw - 4.0, 14.0], 6.0, 0xFF6633); }
            let (c, w, a) = if today { (0x000000, SEMI_BOLD, 1.0) } else { (0xFFFFFF, NORMAL, 0.82) };
            self.text_in(&n.to_string(), [x, y, cw, 12.0], 8.0, c, w, CENTER, None, a);
        }
        let labels = [t("WallClock · camada de baixo", "WallClock · bottom layer", "WallClock · capa de abajo"), t("Chuva · meio", "Rain · middle", "Lluvia · medio"), t("Calendário · cima", "Calendar · top", "Calendario · arriba")].map(|s| (s, self.width(s, 12.0, NORMAL)));
        let mut x = 960.0 - (labels.iter().map(|l| l.1).sum::<f32>() + 48.0) / 2.0;
        for (s, w) in labels { self.text(s, [x, 446.0, w + 4.0, 18.0], 12.0, 0xBCC2CC, NORMAL, LEFT); x += w + 24.0; }
    }

    fn slide(&mut self, step: usize, ring: Option<&Dib>) {
        let s = &slides()[step];
        self.text(&format!("{} {} {STEPS}  ·  {}", step + 1, t("DE", "OF", "DE"), s.kicker), [160.0, 150.0, 470.0, 20.0], 12.0, 0xFF6633, SEMI_BOLD, LEFT);
        self.text(s.title, [160.0, 180.0, 560.0, 56.0], 46.0, 0xFFFFFF, SEMI_BOLD, LEFT);
        self.text(".", [160.0 + self.width(s.title, 46.0, SEMI_BOLD), 180.0, 40.0, 56.0], 46.0, 0xFF6633, SEMI_BOLD, LEFT);
        for (n, line) in s.steps.iter().enumerate() {
            let y = 290.0 + n as f32 * 66.0;
            let b = [160.0, y - 2.0, 28.0, 28.0];
            self.fill(b, 14.0, 0x4A4F57);
            self.text(&(n + 1).to_string(), b, 12.0, 0xFFFFFF, SEMI_BOLD, CENTER);
            self.rich(line, 204.0, y, 426.0, 17.0, 0xE3E6EB, 24.0);
        }
        self.fill([160.0, 500.0, 470.0, 1.0], 0.0, 0x4A4F57);
        self.rich(s.tip, 160.0, 516.0, 470.0, 14.0, 0xBCC2CC, 21.0);
        match step { 0 => self.see(), 1 => self.solve(ring), 2 => self.time(), 3 => self.read_text(), 4 => self.record(), 5 => self.clean(), 6 => self.monitor(), _ => self.wall() }

        // setas dos lados; a da primeira tela fica apagada e a da última não existe
        for (id, x, icon, on) in [(PREV, 32.0, "m15 18-6-6 6-6", step > 0), (NEXT, 1192.0, "m9 18 6-6-6-6", true)] {
            if id == NEXT && step == STEPS - 1 { break; }
            let (b, dim) = ([x, 332.0, 56.0, 56.0], if on { 1.0 } else { 0.3 });
            let hot = on && self.hit(id, b);
            self.fill_a(b, 28.0, 0xFFFFFF, if hot { 0.16 } else { 0.06 } * dim);
            self.line(b, 28.0, 0xFFFFFF, 0.28 * dim, 1.0);
            self.feather(icon, b, 22.0, rgba(0xFFFFFF, dim));
        }
        let mut x = 640.0 - ((STEPS - 1) as f32 * 16.0 + 24.0) / 2.0;
        for n in 0..STEPS { // pontos
            let (on, id) = (n == step, DOT0 + n as i32);
            let w = if on { 24.0 } else { 8.0 };
            let hot = self.hit(id, [x - 3.0, 640.0, w + 6.0, 20.0]);
            self.fill_a([x, 648.0, w, 8.0], 4.0, if on { 0xFF6633 } else { 0xFFFFFF }, if on { 1.0 } else if hot { 0.6 } else { 0.35 });
            x += w + 8.0;
        }
        if step == STEPS - 1 { // última tela: os dois botões no lugar do "Pular"
            let (a, b) = ([160.0, 586.0, 250.0, 48.0], [422.0, 586.0, 120.0, 48.0]);
            let hot = self.hit(TRY, a);
            self.fill(a, 8.0, if hot { 0xFF7A4D } else { 0xFF6633 });
            self.text(t("Experimentar o WallEngine", "Try WallEngine", "Probar WallEngine"), a, 15.0, 0x000000, SEMI_BOLD, CENTER);
            if self.hit(DONE, b) { self.fill_a(b, 8.0, 0xFFFFFF, 0.08); }
            self.line(b, 8.0, 0x9AA1AD, 1.0, 1.0);
            self.text(t("Concluir", "Done", "Terminar"), b, 15.0, 0xFFFFFF, SEMI_BOLD, CENTER);
        } else {
            let s = t("Pular tutorial", "Skip tutorial", "Saltar tutorial");
            let w = self.width(s, 13.0, MEDIUM);
            let c = if self.hit(SKIP, [1240.0 - w - 24.0, 636.0, w + 24.0, 32.0]) { 0xFFFFFF } else { 0xBCC2CC };
            self.text(s, [1240.0 - w - 24.0, 636.0, w + 2.0, 32.0], 13.0, c, MEDIUM, LEFT);
            self.feather("M18 6 6 18M6 6l12 12", [1224.0, 644.0, 16.0, 16.0], 16.0, rgb(c));
        }
    }
}

fn picture(w: u32, h: u32, step: usize, hot: i32, ring: Option<&Dib>) -> Res<(Dib, Vec<(i32, Rect)>)> {
    let cv = Canvas::new(w, h)?;
    let (cw, ch) = (w as f32, h as f32);
    let k = (cw / 1280.0).min(ch / 720.0);
    let mut th = (*app::theme()).clone();
    (th.classic, th.neon, th.dark, th.accent, th.text, th.text2) = (true, false, true, rgb(0xFF6633), rgb(0xFFFFFF), rgb(0xBCC2CC));
    let hits = {
        unsafe { cv.rt.Clear(Some(&rgba(0, 0.85))); cv.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
        let mut s = Sheet { p: Painter::new(&cv.rt, &th, k)?, k, ox: (cw - 1280.0 * k) / 2.0, oy: (ch - 720.0 * k) / 2.0, hot, hits: vec![] };
        s.slide(step, ring);
        s.hits
    };
    Ok((cv.finish()?, hits))
}
fn render() {
    let Some((h, step, hot, ring)) = with(|s| s.wnd.map(|h| (h, s.step, s.hot, s.ring.take()))) else { return };
    let r = win::window_rect(h);
    let (w, ht) = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
    let k = (w as f32 / 1280.0).min(ht as f32 / 720.0);
    let ring = if step != 1 || ring.as_ref().is_some_and(|r| r.0 == k) { ring } else { radial::sample(k).map_err(|e| vizu_core::diag::log(&format!("tutorial: menu do Alt: {e}"))).ok().map(|d| (k, d)) };
    let pic = picture(w, ht, step, hot, ring.as_ref().map(|r| &r.1));
    with(|s| s.ring = ring);
    match pic {
        Ok((d, hits)) => { with(|s| s.hits = hits); win::present(h, &d, r.left, r.top, 255); }
        Err(e) => vizu_core::diag::log(&format!("tutorial: {e}")),
    }
}

/// Fecha e não mostra mais sozinho até a próxima função nova.
fn close() {
    write_dword("TutorialRev", REVISION);
    if let Some(h) = with(|s| { s.ring = None; s.wnd.take() }) { unsafe { let _ = DestroyWindow(h); } }
}
fn go(step: i32) { with(|s| s.step = step.clamp(0, STEPS as i32 - 1) as usize); render(); }
fn click(id: i32) {
    let step = with(|s| s.step) as i32;
    match id {
        PREV => go(step - 1),
        NEXT => go(step + 1),
        TRY => {
            close();
            config::update(|c| (c.rain_enabled, c.wc_on, c.cal_on) = (true, true, true));
            config::save();
            theme::wall_apply();
            app::show(settings::open());
        }
        DONE | SKIP => close(),
        _ if (DOT0..DOT0 + STEPS as i32).contains(&id) => go(id - DOT0),
        _ => {}
    }
}

struct Tut;
impl Window for Tut {
    const CLASS: PCWSTR = w!("VizuTutorial");
    const ARROW: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_MOUSEMOVE => {
                let p = win::point(lp);
                let changed = with(|s| { let hot = s.hits.iter().rev().find(|(_, r)| hit(r, p)).map_or(0, |x| x.0); std::mem::replace(&mut s.hot, hot) != hot });
                if changed { render(); }
                HANDLED
            }
            WM_SETCURSOR => { win::set_cursor(if with(|s| s.hot) != 0 { IDC_HAND } else { IDC_ARROW }); Some(LRESULT(1)) }
            WM_LBUTTONUP => { click(with(|s| s.hot)); HANDLED }
            WM_KEYDOWN => {
                let step = with(|s| s.step) as i32;
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_LEFT => go(step - 1),
                    VK_RETURN if step == STEPS as i32 - 1 => close(),
                    VK_RIGHT | VK_RETURN => go(step + 1),
                    VK_ESCAPE => close(),
                    _ => {}
                }
                HANDLED
            }
            WM_DESTROY => { with(|s| if s.wnd == Some(h) { s.wnd = None; }); HANDLED }
            _ => None,
        }
    }
}

pub fn open() -> Res<()> {
    if let Some(h) = with(|s| s.wnd) { unsafe { let _ = SetForegroundWindow(h); } return Ok(()); }
    let r = win::monitor_info(win::primary_monitor()).rcMonitor;
    let h = win::create::<Tut>(WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW, "Vizu", WS_POPUP, Place::new(r.left, r.top, r.right - r.left, r.bottom - r.top), None)?;
    with(|s| (s.wnd, s.step, s.hot) = (Some(h), 0, 0));
    render();
    unsafe { let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); }
    Ok(())
}
/// Na abertura: mostra se a pessoa ainda não viu esta revisão do tutorial.
pub fn at_startup() { if !lite() && read_dword("TutorialRev", 0) < REVISION { app::show(open()); } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marcas_viram_trechos_em_utf16() {
        let (s, r) = marked("é *um 😀* e #dois#");
        assert_eq!(String::from_utf16(&s).unwrap(), "é um 😀 e dois");
        assert_eq!(r.iter().map(|(r, c)| (r.startPosition, r.length, *c)).collect::<Vec<_>>(), [(2, 5, '*'), (10, 4, '#')]);
    }
    #[test]
    fn toda_marca_fecha() {
        for s in PT.iter().chain(&EN) {
            for l in s.steps.iter().chain([&s.tip]) { let (x, r) = marked(l); assert!(!x.is_empty() && r.len() * 2 == l.chars().filter(|c| "*#^~".contains(*c)).count(), "{l}"); }
        }
    }
    #[test]
    fn as_oito_telas_desenham_e_tem_botoes() {
        let _com = vizu_core::win::Com::sta();
        for step in 0..STEPS {
            let (d, hits) = picture(640, 360, step, 0, None).unwrap();
            assert!(d.pixels().chunks_exact(4).any(|p| p[2] > 200));
            let has = |id| hits.iter().any(|h| h.0 == id);
            assert_eq!((has(PREV), has(NEXT), has(SKIP), has(TRY), has(DONE)), (step > 0, step < 7, step < 7, step == 7, step == 7));
            assert_eq!(hits.iter().filter(|h| h.0 >= DOT0).count(), STEPS);
        }
    }
}

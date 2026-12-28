// ocr_ui.rs - "Ler texto da tela": congela a tela, a pessoa arrasta sobre o texto, o OCR do Windows lê, o texto vai para
// a área de transferência e um cartão oferece tradução para PT / ES / EN (Google Tradutor, com o MyMemory de reserva).
use crate::{app, clipboard::copy_text, clock, toast, win::{self, Place, Window, HANDLED}};
use std::cell::{Cell, RefCell};
use vizu_core::{canvas::Canvas, dib::Dib, error::{Error, Res}, http, i18n::t, ocr, reg::read_bool, text::hs, tf, ui::{kit::{accent_of, on_accent_of}, *}, win::{take_box, Com, Target}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Globalization::*, Graphics::{Direct2D::*, Gdi::*}, System::SystemInformation::GetTickCount64,
    UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

const WM_TRANSLATED: u32 = WM_APP + 60;
/// Leitura pronta, na janela da seleção (já escondida).
const WM_READ: u32 = WM_APP + 61;

// ---------- tradução ----------
pub fn url_encode(s: &str) -> String {
    s.bytes().fold(String::new(), |mut o, c| { if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) { o.push(c as char); } else { o += &format!("%{c:02X}"); } o })
}
fn len16(s: &str) -> usize { s.encode_utf16().count() }
/// Começo do texto com no máximo `n` unidades UTF-16, sem partir um emoji.
pub fn cut(s: &str, n: usize) -> &str {
    let mut k = 0;
    s.char_indices().find(|(_, c)| { k += c.len_utf16(); k > n }).map_or(s, |(i, _)| &s[..i])
}
/// Lê uma string JSON começando nas aspas em j[i]; avança i para depois dela.
fn json_str(j: &[u8], i: &mut usize) -> String {
    let mut out = vec![];
    if j.get(*i) != Some(&b'"') { return String::new(); }
    *i += 1;
    let hex = |at: usize| j.get(at..at + 4).and_then(|h| u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
    while let Some(&c) = j.get(*i).filter(|c| **c != b'"') {
        *i += 1;
        let Some(&e) = (c == b'\\').then(|| j.get(*i)).flatten() else { out.push(c); continue };
        *i += 1;
        match e {
            b'n' => out.push(b'\n'), b't' => out.push(b'\t'), b'r' => out.push(b'\r'), b'b' | b'f' => {}
            b'u' => {
                let mut cp = hex(*i).unwrap_or(0);
                *i += 4;
                if (0xD800..0xDC00).contains(&cp) && j.get(*i..*i + 2) == Some(b"\\u") { if let Some(lo @ 0xDC00..0xE000) = hex(*i + 2) { cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00); *i += 6; } }
                out.extend(char::from_u32(cp).unwrap_or('\u{FFFD}').to_string().bytes());
            }
            _ => out.push(e),
        }
    }
    *i += 1;
    String::from_utf8_lossy(&out).into_owned()
}
/// Resposta do Google: [[["tradução","original",...],...],null,"en",...] -> (tradução, idioma de origem).
fn parse_google(j: &[u8]) -> Option<(String, String)> {
    if j.len() < 4 || j[0] != b'[' { return None; }
    let (mut res, mut from) = (String::new(), String::new());
    let (mut depth, mut item, mut top, mut i) = (0, 0, 0, 0); // item: posição dentro do array de nível 3; top: no nível 1
    while i < j.len() {
        match j[i] {
            b'"' => {
                let s = json_str(j, &mut i);
                match depth { 3 => { if item == 0 && top == 0 { res += &s; } item += 1; } 1 if top == 2 => from = s, _ => {} }
                continue;
            }
            b'[' => { depth += 1; if depth == 3 { item = 0; } }
            b']' => depth -= 1,
            b',' if depth == 1 => top += 1,
            c if depth == 3 && c != b' ' && item == 0 => item = 1, // primeiro item não é string
            _ => {}
        }
        i += 1;
    }
    (!res.is_empty()).then_some((res, from))
}
/// Google Tradutor (acesso gratuito, não oficial).
fn google(text: &str, to: &str) -> Option<(String, String)> { parse_google(&http::get("translate.googleapis.com", &format!("/translate_a/single?client=gtx&sl=auto&tl={to}&dt=t&q={}", url_encode(text)))?) }
fn parse_mymemory(j: &[u8]) -> Option<String> {
    let find = |from: usize, what: &[u8]| j.get(from..)?.windows(what.len()).position(|w| w == what).map(|p| p + from);
    let mut p = find(find(find(0, b"\"translatedText\"")? + 16, b":")? + 1, b"\"")?;
    Some(json_str(j, &mut p)).filter(|r| !r.is_empty())
}
/// Reserva: MyMemory (gratuito, com limite diário). Só aceita 480 caracteres.
fn mymemory(text: &str, src: &str, to: &str) -> Option<String> {
    let s = if src.is_empty() { "en" } else { cut(src, 2) };
    if s == to { return None; }
    parse_mymemory(&http::get("api.mymemory.translated.net", &format!("/get?q={}&langpair={s}%7C{to}", url_encode(cut(text, 480))))?)
}

// ---------- cartão do resultado ----------
#[derive(Clone, Copy, PartialEq, Default)]
enum Step { #[default] Copied, Working, Done, Failed }
#[derive(Default)]
struct Card {
    wnd: Option<HWND>, original: String, shown: String, lang: String, status: String, step: Step,
    /// pt / es / en
    target: &'static str,
    joined: bool,
    /// Botão A/a: mostra e copia em CAIXA ALTA.
    upper: bool,
    hot: Option<usize>, r: [Rect; 8],
    /// Canto da seleção.
    anchor: POINT,
    s: f32, last_hover: u64,
}
const TAGS: [&str; 3] = ["pt", "es", "en"]; // botões 0, 1 e 2
const JOIN: usize = 3;
const WEB: usize = 4;
const CLOSE: usize = 5;
const ORIG: usize = 6;
const CASE: usize = 7;
thread_local! {
    static CARD: RefCell<Card> = RefCell::default();
    static SEL: RefCell<Sel> = RefCell::default();
    static SEL_WND: Cell<Option<HWND>> = const { Cell::new(None) };
}
fn card<R>(f: impl FnOnce(&mut Card) -> R) -> R { CARD.with_borrow_mut(f) }
fn lang_name(tag: &str) -> &str {
    match cut(tag, 2) {
        "pt" => t("português", "Portuguese", "portugués"), "en" => t("inglês", "English", "inglés"), "es" => t("espanhol", "Spanish", "español"),
        "fr" => t("francês", "French", "francés"), "de" => t("alemão", "German", "alemán"), "it" => t("italiano", "Italian", "italiano"), _ => tag,
    }
}
/// CAIXA ALTA pela regra do Windows (acentos e ß corretos).
fn upper_text(s: &str) -> String {
    let src: Vec<u16> = s.encode_utf16().collect();
    if src.is_empty() { return String::new(); }
    let map = |out: Option<&mut [u16]>| unsafe { LCMapStringEx(PCWSTR::null(), LCMAP_UPPERCASE | LCMAP_LINGUISTIC_CASING, &src, out, None, None, LPARAM(0)) };
    let mut out = vec![0; map(None).max(0) as usize];
    if out.is_empty() || map(Some(&mut out)) <= 0 { return s.into(); }
    String::from_utf16_lossy(&out)
}
/// Linhas num parágrafo só; palavra partida com hífen volta a ser uma.
fn join_lines(s: &str) -> String {
    let mut r = String::new();
    for c in s.chars() {
        match c {
            '\r' => {}
            '\n' => if r.ends_with('-') { r.pop(); } else if !r.is_empty() && !r.ends_with(' ') { r.push(' '); },
            _ => r.push(c),
        }
    }
    r
}
impl Card {
    fn text(&self) -> String { if self.joined { join_lines(&self.original) } else { self.original.clone() } }
    /// O que vai para a área de transferência.
    fn out(&self) -> String { if self.upper { upper_text(&self.shown) } else { self.shown.clone() } }
}

fn draw_card(c: &mut Card, th: &Theme) -> Res<Dib> {
    let s = c.s;
    let (w, pad, m, bh) = (440.0 * s, 16.0 * s, Tokens::R_CARD * s, 36.0 * s);
    let (acc, on_acc) = (accent_of(th), on_accent_of(th));
    let tone = |light: f32, dark: f32| if th.dark { rgba(0xFFFFFF, light) } else { rgba(0, dark) };
    let full = c.out();
    let disp = if len16(&full) > 700 { format!("{}…", cut(&full, 700)) } else { full };
    // mede o texto
    let text_w = w - 2.0 * pad - 24.0 * s;
    let text_h = { let probe = Canvas::new(8, 8)?; Painter::new(&probe.rt, th, s)?.paragraph(&disp, 0.0, 0.0, text_w, 14.0, th.text, Para { draw: false, ..Default::default() }) }.min(190.0 * s);
    let h = pad + 20.0 + 10.0 * s + text_h + 36.0 * s + bh + if c.step == Step::Done { 22.0 * s } else { 0.0 } + pad;
    let cv = Canvas::new((w + 2.0 * m) as u32, (h + 2.0 * m) as u32)?;
    unsafe { cv.rt.Clear(Some(&rgba(0, 0.0))); cv.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
    let p = Painter::new(&cv.rt, th, s)?;
    let k = rect(m, m, m + w, m + h);
    let rad = inner_radius(Tokens::R_CARD, 8.0) * s;
    p.shadow(k, rad);
    p.fill(k, rad, if th.classic { rgb(0x4A4F57) } else if th.neon { rgba(0x0E0E10, 0.96) } else if th.dark { rgba(0x161618, 0.97) } else { rgba(0xFAFAFC, 0.98) });
    p.stroke(k, rad, if th.classic { rgb(0x5C6472) } else if th.neon { rgba(neon_color(), 0.42) } else { th.stroke }, s);
    let (x, right, mut y) = (k.left + pad, k.right - pad, k.top + pad);
    let (chip, control) = (Tokens::R_CHIP * s, Tokens::R_CONTROL * s);
    // cabeçalho
    let col = match c.step { Step::Failed => rgb(0xFF453A), Step::Working => th.text2, _ => rgb(if th.dark { 0x30D158 } else { 0x248A3D }) };
    let icon = c.step != Step::Working;
    if icon { p.feather_icon(if c.step == Step::Failed { "alert-circle" } else { "check" }, rect(x, y, x + 20.0, y + 20.0), control, col); }
    p.text(&c.status, rect(x + if icon { 24.0 * s } else { 0.0 }, y, right - 30.0 * s, y + 20.0), 11.0, col, SEMI_BOLD, LEFT);
    c.r[CLOSE] = rect(right - 24.0 * s, y - 2.0 * s, right, y + 22.0 * s);
    if c.hot == Some(CLOSE) { p.fill(c.r[CLOSE], chip, tone(0.10, 0.06)); }
    p.feather_icon("x", c.r[CLOSE], control, th.text2);
    y += 30.0 * s;
    // texto
    let b = rect(x, y, right, y + text_h + 24.0 * s);
    p.fill(b, Tokens::R_CARD * s, if th.classic { rgb(0x23272E) } else { tone(0.05, 0.04) });
    unsafe { p.rt.PushAxisAlignedClip(&rect(b.left, b.top + 10.0 * s, b.right, b.bottom - 10.0 * s), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }
    p.paragraph(&disp, b.left + 12.0 * s, b.top + 12.0 * s, text_w, 14.0, th.text, Para { draw: true, ..Default::default() });
    unsafe { p.rt.PopAxisAlignedClip(); }
    y = b.bottom + 12.0 * s;
    // botões
    let (line, hover) = (tone(0.16, 0.12), tone(0.08, 0.05));
    p.text(t("Traduzir:", "Translate:", "Traducir:"), rect(x, y, x + 64.0 * s, y + bh), 12.0, th.text2, NORMAL, LEFT);
    let mut bx = x + 66.0 * s;
    for (i, tag) in TAGS.into_iter().enumerate() {
        let b = rect(bx, y, bx + 46.0 * s, y + bh);
        c.r[i] = b;
        let mut sel = c.step != Step::Copied && c.target == tag;
        let same = cut(&c.lang, 2) == tag && !sel;
        if c.step == Step::Copied && !same && tag == t("pt", "en", "es") { sel = true; } // sugere o idioma da pessoa
        if sel { p.fill(b, chip, acc); } else { if c.hot == Some(i) { p.fill(b, chip, hover); } p.stroke(b, chip, if th.neon { rgba(neon_color(), 0.5) } else { line }, s); }
        let tc = if sel { on_acc } else { th.text };
        p.text(&tag.to_uppercase(), b, 12.0, if same { Color { a: 0.45, ..tc } } else { tc }, BOLD, CENTER);
        bx += 54.0 * s;
    }
    let mut rx = right;
    for i in [WEB, JOIN] {
        let b = rect(rx - 32.0 * s, y, rx, y + bh);
        c.r[i] = b;
        if i == JOIN && c.joined { p.fill(b, chip, tone(0.14, 0.08)); } else if c.hot == Some(i) { p.fill(b, chip, hover); }
        p.stroke(b, chip, line, s);
        p.feather_icon(if i == WEB { "external-link" } else { "align-justify" }, b, control, th.text);
        rx -= 40.0 * s;
    }
    let b = rect(rx - 40.0 * s, y, rx, y + bh); // A/a: CAIXA ALTA liga e desliga
    c.r[CASE] = b;
    if c.upper { p.fill(b, chip, acc); } else { if c.hot == Some(CASE) { p.fill(b, chip, hover); } p.stroke(b, chip, line, s); }
    p.text("A/a", b, 12.0, if c.upper { on_acc } else { th.text }, BOLD, CENTER);
    y += bh;
    c.r[ORIG] = Rect::default();
    if c.step == Step::Done {
        c.r[ORIG] = rect(x, y + 6.0 * s, x + 160.0 * s, y + 22.0 * s);
        p.text(t("Copiar o original", "Copy the original", "Copiar el original"), c.r[ORIG], 12.0, if c.hot == Some(ORIG) { th.text } else { th.text2 }, SEMI_BOLD, LEFT);
    }
    drop(p);
    cv.finish()
}
fn render() {
    let th = app::theme();
    let Some((h, d, at, m)) = card(|c| Some((c.wnd?, draw_card(c, &th).ok()?, c.anchor, (Tokens::R_CARD * c.s) as i32))) else { return };
    // abaixo da seleção, dentro da área de trabalho do monitor
    let r = win::monitor_info(unsafe { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) }).rcWork;
    let sz = d.size();
    win::present(h, &d, (at.x - m).min(r.right - sz.cx).max(r.left), at.y.min(r.bottom - sz.cy).max(r.top), 255);
}

/// `res`: tradução e idioma de origem.
struct Translated { res: Option<(String, String)>, to: &'static str, partial: bool }
fn translate(to: &'static str) {
    let Some((w, text, lang)) = card(|c| {
        if c.step == Step::Working { return None; }
        (c.step, c.target, c.status) = (Step::Working, to, t("Traduzindo…", "Translating…", "Traduciendo…").into());
        Some((Target::new(c.wnd?), c.text(), c.lang.clone()))
    }) else { return };
    render();
    std::thread::spawn(move || {
        let q = cut(&text, 4500); // limite do endereço da consulta
        let mut r = Translated { res: google(q, to), to, partial: q.len() < text.len() };
        if r.res.is_none() { r.res = mymemory(q, &lang, to).map(|s| (s, String::new())); r.partial |= len16(q) > 480; }
        w.post_box(WM_TRANSLATED, 0, r);
    });
}
fn close_card() { if let Some(h) = card(|c| c.wnd.take()) { unsafe { let _ = DestroyWindow(h); } } }
fn card_click(h: HWND, at: Option<usize>) {
    let Some(id) = at else { // arrasta o cartão
        unsafe { let _ = ReleaseCapture(); SendMessageW(h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), None); }
        return;
    };
    let copy = match id {
        0..3 => return translate(TAGS[id]),
        JOIN => card(|c| { c.joined = !c.joined; (c.step != Step::Done).then(|| { c.shown = c.text(); c.out() }) }),
        WEB => {
            let (text, to) = card(|c| (c.text(), if c.target.is_empty() { "pt" } else { c.target }));
            win::open(&format!("https://translate.google.com/?sl=auto&tl={to}&op=translate&text={}", url_encode(cut(&text, 4000))), "");
            return;
        }
        CASE => card(|c| { c.upper = !c.upper; (c.step != Step::Working).then(|| c.out()) }),
        ORIG => card(|c| { c.shown = c.text(); (c.step, c.status) = (Step::Copied, t("Original copiado", "Original copied", "Original copiado").into()); Some(c.shown.clone()) }),
        _ => return close_card(),
    };
    if let Some(s) = copy { copy_text(&s); }
    render();
}
struct CardWnd;
impl Window for CardWnd {
    const CLASS: PCWSTR = w!("DesignThumbsOcrCard");
    fn message(h: HWND, m: u32, _wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let at = || { let p = win::point(lp); card(|c| c.r.iter().position(|r| hit(r, p))) };
        match m {
            WM_MOUSEMOVE => {
                let hot = at();
                if card(|c| { c.last_hover = unsafe { GetTickCount64() }; std::mem::replace(&mut c.hot, hot) != hot }) { render(); }
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
            }
            WM_MOUSELEAVE => { card(|c| (c.hot, c.last_hover) = (None, unsafe { GetTickCount64() })); render(); }
            WM_SETCURSOR => { win::set_cursor(if card(|c| c.hot.is_some()) { IDC_HAND } else { IDC_ARROW }); return Some(LRESULT(1)); }
            WM_LBUTTONDOWN => card_click(h, at()),
            WM_TRANSLATED => if let Some(r) = unsafe { take_box::<Translated>(lp) } {
                let copy = card(|c| {
                    if r.to != c.target { return None; }
                    let Some((text, from)) = r.res else {
                        (c.step, c.status) = (Step::Failed, t("Não deu para traduzir agora (sem internet?)", "Couldn't translate now (offline?)", "No se pudo traducir ahora (¿sin internet?)").into());
                        return Some(None);
                    };
                    let from = if from.is_empty() { &c.lang } else { &from };
                    let head = if r.partial { t("Tradução parcial (texto longo) · ", "Partial translation (long text) · ", "Traducción parcial (texto largo) · ") } else { t("Tradução copiada · ", "Translation copied · ", "Traducción copiada · ") };
                    c.status = format!("{head}{} › {}", lang_name(from), lang_name(r.to));
                    (c.step, c.shown) = (Step::Done, text);
                    Some(Some(c.out()))
                });
                if let Some(Some(s)) = &copy { copy_text(s); }
                if copy.is_some() { render(); }
            },
            WM_TIMER => if card(|c| c.hot.is_none() && c.step != Step::Working && unsafe { GetTickCount64() } - c.last_hover > 15000) && !win::cursor_over(h) { close_card(); }, // some sozinho após 15 s sem o mouse em cima
            WM_DESTROY => card(|c| if c.wnd == Some(h) { c.wnd = None; }),
            _ => return None,
        }
        HANDLED
    }
}
fn show_card(text: &str, lang: &str, anchor: POINT) -> Res<()> {
    close_card();
    let (mut dx, mut dy) = (96, 96);
    unsafe { let _ = GetDpiForMonitor(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dx, &mut dy); }
    let mut status = t("Copiado", "Copied", "Copiado").to_string();
    if !lang.is_empty() { status += &tf!((" · {} detectado", " · {} detected", " · {} detectado"), lang_name(lang)); }
    let mut c = Card { original: text.into(), lang: lang.into(), status, anchor, joined: read_bool("OcrJoin", true), s: dx as f32 / 96.0, last_hover: unsafe { GetTickCount64() }, ..Default::default() };
    c.shown = c.text();
    CARD.set(c);
    let h = win::create::<CardWnd>(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE, "OCR", WS_POPUP, Place::new(anchor.x, anchor.y, 10, 10), None)?;
    card(|c| c.wnd = Some(h));
    render();
    unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    win::timer(h, 1, 1000);
    Ok(())
}

// ---------- seleção na tela congelada ----------
#[derive(Default)]
struct Sel { shot: Option<Dib>, dim: Option<Dib>, x: i32, y: i32, drag: bool, a: POINT, b: POINT, accent: u32 }
impl Sel { fn rect(&self) -> RECT { let (a, b) = (self.a, self.b); RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x), bottom: a.y.max(b.y) } } }
fn sel<R>(f: impl FnOnce(&mut Sel) -> R) -> R { SEL.with_borrow_mut(f) }
fn close_sel() {
    if let Some(h) = SEL_WND.take() { unsafe { let _ = DestroyWindow(h); } }
    drop(SEL.take());
}
/// DC de memória com um bitmap escolhido; devolve tudo como estava ao sair.
struct MemDc(HDC, HGDIOBJ);
impl MemDc { fn new(like: HDC, b: HBITMAP) -> Self { unsafe { let d = CreateCompatibleDC(Some(like)); Self(d, SelectObject(d, b.into())) } } }
impl Drop for MemDc { fn drop(&mut self) { unsafe { SelectObject(self.0, self.1); let _ = DeleteDC(self.0); } } }
fn screen<R>(f: impl FnOnce(HDC) -> R) -> R { unsafe { let d = GetDC(None); let r = f(d); ReleaseDC(None, d); r } }

/// Ampliação do recorte: o OCR acerta mais em texto pequeno.
fn zoom(w: i32, h: i32) -> i32 { let mut k = if h < 120 || w < 300 { 3 } else if h < 300 { 2 } else { 1 }; while k > 1 && (w * k > 4000 || h * k > 4000) { k -= 1; } k }
struct Reading { read: Res<ocr::Read>, at: POINT }
fn finish(h: HWND) {
    let work = sel(|s| {
        let r = s.rect();
        let (w, ht) = (r.right - r.left, r.bottom - r.top);
        if w < 6 || ht < 6 { return None; }
        let k = zoom(w, ht);
        let mut d = Dib::new((w * k) as u32, (ht * k) as u32)?;
        let shot = s.shot.as_ref()?;
        screen(|dc| unsafe {
            let (src, dst) = (MemDc::new(dc, shot.handle()), MemDc::new(dc, d.handle()));
            SetStretchBltMode(dst.0, HALFTONE);
            let _ = SetBrushOrgEx(dst.0, 0, 0, None);
            let _ = StretchBlt(dst.0, 0, 0, w * k, ht * k, Some(src.0), r.left, r.top, w, ht, SRCCOPY);
        });
        for p in d.pixels_mut().chunks_exact_mut(4) { p[3] = 255; }
        Some((d, POINT { x: s.x + r.left, y: s.y + r.bottom + 8 }))
    });
    let Some((d, at)) = work else { return close_sel() };
    // A leitura sai da thread da janela; a janela, escondida, espera o resultado.
    unsafe { let _ = ShowWindow(h, SW_HIDE); }
    drop(SEL.take());
    let to = Target::new(h);
    std::thread::spawn(move || {
        let _com = Com::mta();
        to.post_box(WM_READ, 0, Reading { read: ocr::recognize(d.pixels(), d.w, d.ht, d.stride(), true), at });
    });
}
fn done(r: Reading) {
    let Ok(read) = r.read else {
        unsafe { MessageBoxW(None, &hs(t("O leitor de texto do Windows não está disponível neste PC.\n\nEle vem no Windows 10 e 11; confira em Configurações › Hora e idioma › Idioma se há um idioma com \"Reconhecimento óptico de caracteres\".",
            "The Windows text reader isn't available on this PC.\n\nIt ships with Windows 10 and 11; check Settings › Time & language › Language for a language with \"Optical character recognition\".",
            "El lector de texto de Windows no está disponible en este PC.\n\nViene con Windows 10 y 11; revisa en Configuración › Hora e idioma › Idioma si hay un idioma con \"Reconocimiento óptico de caracteres\".")),
            w!("Vizu"), MB_OK | MB_ICONINFORMATION | MB_TOPMOST); }
        return;
    };
    if read.text.is_empty() {
        return toast::show(t("Nenhum texto encontrado", "No text found", "No se encontró texto"), t("Tente selecionar uma área maior ou mais nítida.", "Try a larger or sharper area.", "Prueba un área más grande o más nítida."), 4000, toast::State::Error);
    }
    copy_text(&if read_bool("OcrJoin", true) { join_lines(&read.text) } else { read.text.clone() });
    app::show(show_card(&read.text, &read.lang, r.at));
}
fn paint_sel(dc: HDC, s: &Sel) {
    let (Some(shot), Some(dim)) = (&s.shot, &s.dim) else { return };
    let (w, h) = (shot.w as i32, shot.ht as i32);
    let ink = |rgb: u32| COLORREF((rgb >> 16 & 255) | (rgb & 0xFF00) | (rgb & 255) << 16);
    unsafe {
        let back = CreateCompatibleBitmap(dc, w, h);
        {
            let (mem, src) = (MemDc::new(dc, back), MemDc::new(dc, dim.handle()));
            let _ = BitBlt(mem.0, 0, 0, w, h, Some(src.0), 0, 0, SRCCOPY);
            let label = |text: &str, x: i32, y: i32| { let _ = TextOutW(mem.0, x, y, &text.encode_utf16().collect::<Vec<_>>()); };
            let r = s.rect();
            if s.drag && r.right > r.left && r.bottom > r.top {
                let clear = MemDc::new(dc, shot.handle());
                let _ = BitBlt(mem.0, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(clear.0), r.left, r.top, SRCCOPY);
                let pen = CreatePen(PS_SOLID, 2, ink(s.accent));
                let (op, ob) = (SelectObject(mem.0, pen.into()), SelectObject(mem.0, GetStockObject(NULL_BRUSH)));
                let _ = Rectangle(mem.0, r.left - 1, r.top - 1, r.right + 1, r.bottom + 1);
                SelectObject(mem.0, op); SelectObject(mem.0, ob);
                let _ = DeleteObject(pen.into());
                SetBkColor(mem.0, ink(s.accent));
                SetTextColor(mem.0, ink(if (s.accent >> 16 & 255) + (s.accent >> 8 & 255) + (s.accent & 255) > 450 { 0x0E0E10 } else { 0xFFFFFF }));
                label(&format!(" {} × {} ", r.right - r.left, r.bottom - r.top), r.left, (r.top - 20).max(0));
            }
            // dica no alto da tela principal
            let hint = t("   Arraste sobre o texto  ·  Esc cancela   ", "   Drag over the text  ·  Esc cancels   ", "   Arrastra sobre el texto  ·  Esc cancela   ");
            SetBkColor(mem.0, ink(0x141416)); SetTextColor(mem.0, ink(0xE8E8EA));
            let mut sz = SIZE::default();
            let _ = GetTextExtentPoint32W(mem.0, &hint.encode_utf16().collect::<Vec<_>>(), &mut sz);
            label(hint, GetSystemMetrics(SM_CXSCREEN) / 2 - s.x - sz.cx / 2, 24 - s.y);
            let _ = BitBlt(dc, 0, 0, w, h, Some(mem.0), 0, 0, SRCCOPY);
        }
        let _ = DeleteObject(back.into());
    }
}
struct SelWnd;
impl Window for SelWnd {
    const CLASS: PCWSTR = w!("DesignThumbsOcrSel");
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                unsafe { let dc = BeginPaint(h, &mut ps); sel(|s| paint_sel(dc, s)); let _ = EndPaint(h, &ps); }
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SETCURSOR => { win::set_cursor(IDC_CROSS); return Some(LRESULT(1)); }
            WM_LBUTTONDOWN => { let p = win::point(lp); sel(|s| (s.drag, s.a, s.b) = (true, p, p)); unsafe { SetCapture(h); } }
            WM_MOUSEMOVE => if sel(|s| { if s.drag { s.b = win::point(lp); } s.drag }) { win::invalidate(h); },
            WM_LBUTTONUP => if sel(|s| { let d = std::mem::take(&mut s.drag); if d { s.b = win::point(lp); } d }) { unsafe { let _ = ReleaseCapture(); } finish(h); },
            WM_RBUTTONUP => close_sel(),
            WM_KEYDOWN => if wp.0 == VK_ESCAPE.0 as usize { close_sel(); },
            WM_READ => if let Some(r) = unsafe { take_box::<Reading>(lp) } { close_sel(); done(*r); },
            _ => return None,
        }
        HANDLED
    }
}
/// A tela inteira (todos os monitores), sem o relógio.
fn capture() -> Res<Sel> {
    let m = |i| unsafe { GetSystemMetrics(i) };
    let (x, y, w, h) = (m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN));
    let new = || Dib::new(w.max(0) as u32, h.max(0) as u32).ok_or_else(|| Error::msg(t("sem memória", "out of memory", "sin memoria")));
    let (shot, mut dim) = (new()?, new()?);
    let clock = clock::window().filter(|c| win::visible(*c));
    if let Some(c) = clock { unsafe { let _ = ShowWindow(c, SW_HIDE); } }
    let r = screen(|dc| unsafe { let mem = MemDc::new(dc, shot.handle()); BitBlt(mem.0, 0, 0, w, h, Some(dc), x, y, SRCCOPY | CAPTUREBLT) });
    if let Some(c) = clock { unsafe { let _ = ShowWindow(c, SW_SHOWNOACTIVATE); } }
    r?;
    for (d, s) in dim.pixels_mut().iter_mut().zip(shot.pixels()) { *d = (*s as u32 * 52 / 100) as u8; } // escurece ~48%
    Ok(Sel { shot: Some(shot), dim: Some(dim), x, y, ..Default::default() })
}
/// Começa a seleção na tela (StartOcr).
pub fn start() -> Res<()> {
    if SEL_WND.get().is_some() { return Ok(()); }
    close_card();
    let mut s = capture()?;
    let th = app::theme();
    s.accent = if th.classic { 0xFF6633 } else if th.neon { neon_color() } else if vizu_core::config::cfg().theme_mode == ThemeMode::Windows as u32 { system_accent() } else { 0xFFFFFF };
    let (x, y, d) = (s.x, s.y, s.shot.as_ref().map_or(SIZE::default(), Dib::size));
    SEL.set(s);
    let h = win::create::<SelWnd>(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "OCR", WS_POPUP, Place::new(x, y, d.cx, d.cy), None).inspect_err(|_| drop(SEL.take()))?;
    SEL_WND.set(Some(h));
    unsafe { let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); let _ = SetFocus(Some(h)); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn junta_linhas_e_hifen() {
        assert_eq!(join_lines("uma pala-\r\nvra e\r\n outra\n\nfim"), "uma palavra e  outra fim");
        assert_eq!(join_lines("\n a"), " a");
    }
    #[test]
    fn caixa_alta_do_windows() { assert_eq!((upper_text("ação é"), upper_text("")), ("AÇÃO É".into(), String::new())); }
    #[test]
    fn corta_sem_partir_emoji() { assert_eq!((cut("a😀b", 2), cut("a😀b", 3), cut("ab", 9), cut("pt-BR", 2)), ("a", "a😀", "ab", "pt")); }
    #[test]
    fn endereco() { assert_eq!(url_encode("a b/ç~"), "a%20b%2F%C3%A7~"); }
    #[test]
    fn resposta_do_google() {
        let j = r#"[[["Olá, \"mundo\".\n","Hello",null,null,1],["Tchau \ud83d\ude00","Bye",null],[null,null,"x"]],null,"en",null,[["a"]]]"#;
        assert_eq!(parse_google(j.as_bytes()), Some(("Olá, \"mundo\".\nTchau 😀".into(), "en".into())));
        for bad in ["", "[]", "<html>", "[[[null,\"x\"]]]", "[[[\"a\\u12"] { let _ = parse_google(bad.as_bytes()); }
        assert_eq!(parse_google(b"[[[null,\"x\"]],null,\"en\"]"), None);
    }
    #[test]
    fn resposta_do_mymemory() {
        assert_eq!(parse_mymemory(br#"{"responseData":{"translatedText": "ol\u00e1","match":1}}"#), Some("olá".into()));
        assert_eq!(parse_mymemory(b"{\"translatedText\":\"\"}"), None);
        assert_eq!(parse_mymemory(b"{\"translatedText\""), None);
    }
    #[test]
    fn amplia_texto_pequeno() { assert_eq!((zoom(200, 50), zoom(800, 200), zoom(800, 800), zoom(3000, 60)), (3, 2, 1, 1)); }
}

// clipboard.rs - histórico da área de transferência: quem escuta (AddClipboardFormatListener) e a janela com a lista.
// As regras do que pode ser guardado, os limites e a cifra ficam no vizu_core::clip_store.
// Desligado por padrão, fora da edição Lite. Nada do que passa por aqui vai para o log, os relatórios ou a internet.
use crate::{app, settings, win::{self, Place, Window, HANDLED}};
use std::{cell::{Cell, RefCell}, collections::HashMap, path::PathBuf};
use vizu_core::{clip_store::*, config::lite, error::Res, i18n::t, reg::{read_bool, read_str, write_bool}, sealed, text::{data_path, from_wide}, tf, ui::{kit::{accent_of, on_accent_of}, *}, win::{take_box, Com, Target}};
use windows::{core::{w, Owned, PCWSTR, PWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Gdi::*},
    System::{DataExchange::*, Memory::*, Ole::*, SystemInformation::GetTickCount, Threading::*, Time::FileTimeToSystemTime}, Storage::FileSystem::{FileTimeToLocalFileTime, GetFileAttributesW, INVALID_FILE_ATTRIBUTES},
    UI::{HiDpi::*, Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, Shell::{DragQueryFileW, CFSTR_PREFERREDDROPEFFECT, DROPFILES, HDROP}, WindowsAndMessaging::*}}};
use windows_numerics::{Matrix3x2, Vector2};

const WM_IMAGE: u32 = WM_APP + 1;
const T_RETRY: usize = 1;
const T_SAVE: usize = 2;

// ---------- escuta ----------
#[derive(Default)]
struct Engine {
    /// Janela invisível que recebe WM_CLIPBOARDUPDATE.
    wnd: Option<HWND>,
    /// Lido do disco no primeiro uso.
    store: Option<Store>,
    dirty: bool,
    /// Número da cópia que o próprio histórico fez.
    own: u32,
    /// Muda ao desligar ou apagar tudo: imagem ainda em preparo é descartada.
    gen: u32,
    /// A área de transferência estava ocupada.
    tries: u32,
}
thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::default();
    static UI: RefCell<Ui> = RefCell::default();
    static WND: Cell<Option<HWND>> = const { Cell::new(None) };
}
fn engine<R>(f: impl FnOnce(&mut Engine) -> R) -> R { ENGINE.with_borrow_mut(f) }
fn store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    engine(|e| f(e.store.get_or_insert_with(|| {
        let mut s = Store::new(data_path("area-de-transferencia").unwrap_or_else(|| PathBuf::from("\0"))); // sem a pasta de dados: caminho que nunca abre, a lista vale só na memória
        s.load();
        s
    })))
}
pub fn on() -> bool { !lite() && read_bool("ClipOn", false) }
fn save_now() {
    let h = engine(|e| { if e.dirty && e.store.as_ref().is_some_and(|s| s.save()) { e.dirty = false; } e.wnd });
    if let Some(h) = h { win::kill_timer(h, T_SAVE); }
}
/// Apagar e fixar gravam na hora; uma cópia nova espera 1 s (várias seguidas viram uma gravação).
fn changed(now: bool) {
    let h = engine(|e| { e.dirty = true; e.wnd });
    match h { Some(h) if !now => win::timer(h, T_SAVE, 1000), _ => save_now() }
    repaint();
}
/// Programa dono da janela; vazio = não deu para saber.
fn exe_of(h: HWND) -> String {
    let (mut pid, mut path, mut n) = (0, [0u16; 520], 520);
    unsafe {
        if h.is_invalid() || GetWindowThreadProcessId(h, Some(&mut pid)) == 0 || pid == 0 { return String::new(); }
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let p = Owned::new(p);
        if QueryFullProcessImageNameW(*p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).is_err() { return String::new(); }
    }
    from_wide(&path)
}
fn format(name: PCWSTR) -> u32 { unsafe { RegisterClipboardFormatW(name) } }
fn has(f: u32) -> bool { unsafe { IsClipboardFormatAvailable(f) }.is_ok() }
/// A área de transferência aberta; fecha ao sair.
struct Clip;
impl Clip { fn open(h: Option<HWND>) -> Option<Self> { unsafe { OpenClipboard(h) }.ok().map(|_| Self) } }
impl Drop for Clip { fn drop(&mut self) { unsafe { let _ = CloseClipboard(); } } }
impl Clip {
    fn bytes(&self, f: u32, limit: usize) -> Option<Vec<u8>> {
        unsafe {
            let h = HGLOBAL(GetClipboardData(f).ok()?.0);
            let n = GlobalSize(h);
            if n == 0 || n > limit { return None; }
            let p = GlobalLock(h) as *const u8;
            if p.is_null() { return None; }
            let v = std::slice::from_raw_parts(p, n).to_vec();
            let _ = GlobalUnlock(h);
            Some(v)
        }
    }
    fn files(&self) -> Option<Vec<u16>> {
        let d = HDROP(unsafe { GetClipboardData(CF_HDROP.0 as u32) }.ok()?.0);
        let mut out = vec![];
        for i in 0..unsafe { DragQueryFileW(d, u32::MAX, None) } {
            let mut f = vec![0u16; unsafe { DragQueryFileW(d, i, None) } as usize + 1];
            unsafe { DragQueryFileW(d, i, Some(&mut f)); }
            f.pop();
            if i > 0 { out.push(b'\n' as u16); }
            out.extend(f);
        }
        Some(out)
    }
}
fn wipe16(v: &mut Vec<u16>) { sealed::wipe(unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, v.len() * 2) }); v.clear(); }

struct Shot { it: Item, raw: Vec<u8>, png: bool, gen: u32 }
struct Made { it: Item, png: Vec<u8>, gen: u32 }
/// Algo foi copiado.
fn read(h: HWND) {
    let seq = unsafe { GetClipboardSequenceNumber() };
    if !on() || engine(|e| e.own == seq) { return engine(|e| e.tries = 0); }
    // O dono é lido ANTES de abrir: com a área de transferência aberta por nós ele pode vir vazio.
    let owner = unsafe { GetClipboardOwner() }.ok().filter(|o| !o.is_invalid());
    let (from, front, extra) = (owner.map_or(String::new(), exe_of), exe_of(unsafe { GetForegroundWindow() }), read_str("ClipIgnore", ""));
    let Some(clip) = Clip::open(Some(h)).filter(|_| unsafe { GetClipboardSequenceNumber() } == seq) else { // mudou no meio: o dono lido não vale mais
        // outro programa ainda está usando: tenta de novo por até 1 s
        if engine(|e| { e.tries += 1; if e.tries > 10 { e.tries = 0; } e.tries > 0 }) { win::timer(h, T_RETRY, 100); }
        return;
    };
    engine(|e| e.tries = 0);
    // Regras de privacidade antes de ler qualquer conteúdo.
    let (exclude, history, viewer, png) = (format(w!("ExcludeClipboardContentFromMonitorProcessing")), format(w!("CanIncludeInClipboardHistory")), format(w!("Clipboard Viewer Ignore")), format(w!("PNG")));
    let m = Marks { exclude: has(exclude), viewer_ignore: has(viewer), history: has(history).then(|| clip.bytes(history, 4096).and_then(|b| b.first_chunk().map(|c| u32::from_le_bytes(*c))).unwrap_or(0)) }; // ilegível = 0 = não guardar
    if !may_store(&m) || !source_ok(owner.is_some(), &from, &front, &extra) { return; }
    let mut it = Item { when: now(), app: stem(if owner.is_some() { &from } else { &front }).into(), ..Default::default() };
    let mut got = false;
    if let Some(f) = has(CF_HDROP.0 as u32).then(|| clip.files()).flatten() {
        (got, it.kind, it.text) = (!f.is_empty(), Type::Files, f);
    } else if let Some(mut b) = has(CF_UNICODETEXT.0 as u32).then(|| clip.bytes(CF_UNICODETEXT.0 as u32, (MAX_TEXT + 1) * 2 + 4096)).flatten() {
        it.text = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        sealed::wipe(&mut b);
        let mut s = String::from_utf16_lossy(&it.text);
        (it.kind, got) = (type_of(&s), !s.trim().is_empty());
        let secret = secret_link(&s);
        sealed::wipe(unsafe { s.as_bytes_mut() });
        if secret { return wipe16(&mut it.text); }
    }
    let mut shot = None;
    if !got {
        shot = has(png).then(|| clip.bytes(png, MAX_IMAGE)).flatten().map(|b| (b, true)).or_else(|| has(CF_DIB.0 as u32).then(|| clip.bytes(CF_DIB.0 as u32, MAX_RAW)).flatten().map(|b| (b, false)));
    }
    drop(clip);
    if got { if store(|s| s.add(it, None)) { changed(false); } return; }
    let Some((raw, png)) = shot else { return };
    // Imagem: o PNG e a miniatura são feitos fora da tela; quem guarda é sempre a thread principal.
    it.text.clear(); it.kind = Type::Image;
    let (s, to) = (Shot { it, raw, png, gen: engine(|e| e.gen) }, Target::new(h));
    std::thread::spawn(move || {
        let _com = Com::mta();
        let Shot { mut it, mut raw, png, gen } = s;
        if !png { match dib_to_bmp(&raw) { Some(b) => raw = b, None => return } }
        if let Some(png) = make_image(&raw, png, &mut it) { to.post_box(WM_IMAGE, 0, Made { it, png, gen }); }
    });
}
struct Listen;
impl Window for Listen {
    const CLASS: PCWSTR = w!("VizuClipListen");
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_CLIPBOARDUPDATE => { engine(|e| e.tries = 0); read(h); }
            WM_TIMER => { win::kill_timer(h, wp.0); match wp.0 { T_RETRY => read(h), T_SAVE => save_now(), _ => {} } }
            WM_IMAGE => if let Some(s) = unsafe { take_box::<Made>(lp) } { if s.gen == engine(|e| e.gen) && on() && store(|l| l.add(s.it, Some(&s.png))) { changed(false); } },
            _ => return None,
        }
        HANDLED
    }
}
fn stop() { if let Some(h) = engine(|e| e.wnd.take()) { unsafe { let _ = RemoveClipboardFormatListener(h); let _ = DestroyWindow(h); } } }
/// Liga ou desliga a escuta conforme o ajuste.
pub fn sync() {
    match (on(), engine(|e| e.wnd)) {
        (true, None) => {
            let Ok(h) = win::create::<Listen>(Default::default(), "", Default::default(), Place::new(0, 0, 0, 0), Some(HWND_MESSAGE)) else { return };
            if unsafe { AddClipboardFormatListener(h) }.is_ok() { engine(|e| e.wnd = Some(h)); } else { unsafe { let _ = DestroyWindow(h); } }
        }
        (false, Some(_)) => { save_now(); engine(|e| e.gen += 1); stop(); }
        _ => {}
    }
}
/// Grava o que falta e fecha.
pub fn shutdown() { save_now(); stop(); }

// ---------- copiar de novo ----------
/// 24 bits sobre branco, de baixo para cima (CF_DIB).
fn dib24(px: &Pixels) -> Vec<u8> {
    let (w, h) = (px.w as usize, px.h as usize);
    let row = (w * 3 + 3) & !3;
    let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: px.w as i32, biHeight: px.h as i32, biPlanes: 1, biBitCount: 24, ..Default::default() };
    let mut out = as_bytes(&head).to_vec();
    out.resize(out.len() + row * h, 0);
    for (y, d) in out[size_of::<BITMAPINFOHEADER>()..].chunks_exact_mut(row.max(1)).enumerate() {
        for (s, d) in px.bgra[(h - 1 - y) * w * 4..][..w * 4].chunks_exact(4).zip(d.chunks_exact_mut(3)) { for c in 0..3 { d[c] = s[c].wrapping_add(255 - s[3]); } }
    }
    out
}
fn as_bytes<T: Copy>(v: &T) -> &[u8] { unsafe { std::slice::from_raw_parts(v as *const T as *const u8, size_of::<T>()) } }
fn bytes16(v: &[u16]) -> Vec<u8> { v.iter().flat_map(|c| c.to_le_bytes()).collect() }
/// CF_HDROP com os arquivos que ainda existem; None se nenhum existe.
fn drop_files(text: &[u16]) -> Option<Vec<u8>> {
    let mut b = as_bytes(&DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() }).to_vec();
    let n = b.len();
    for f in text.split(|c| *c == b'\n' as u16) {
        let z: Vec<u16> = f.iter().copied().chain([0]).collect();
        if unsafe { GetFileAttributesW(PCWSTR(z.as_ptr())) } != INVALID_FILE_ATTRIBUTES { b.extend(bytes16(&z)); }
    }
    (b.len() > n).then(|| { b.extend([0, 0]); b })
}
fn global(b: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let m = GlobalAlloc(GMEM_MOVEABLE, b.len()).ok()?;
        let p = GlobalLock(m) as *mut u8;
        if p.is_null() { let _ = GlobalFree(Some(m)); return None; }
        p.copy_from_nonoverlapping(b.as_ptr(), b.len());
        let _ = GlobalUnlock(m);
        Some(m)
    }
}
/// Texto na área de transferência (CopyText). false: outro programa a está usando.
pub fn copy_text(s: &str) -> bool { put(&[(CF_UNICODETEXT.0 as u32, bytes16(&s.encode_utf16().chain([0]).collect::<Vec<_>>()))]) }
fn put(data: &[(u32, Vec<u8>)]) -> bool {
    let (Some(_clip), mut ok) = (Clip::open(Some(app::main_wnd())), false) else { return false };
    unsafe { let _ = EmptyClipboard(); }
    for (f, b) in data {
        let Some(m) = global(b) else { continue };
        if unsafe { SetClipboardData(*f, Some(HANDLE(m.0))) }.is_ok() { ok = true; } else { unsafe { let _ = GlobalFree(Some(m)); } }
    }
    ok
}
/// Err: o que dizer à pessoa (vazio se o item já não existe).
fn copy(id: u32) -> Result<(), &'static str> {
    let data = store(|s| {
        let it = s.find(id).ok_or("")?;
        Ok(match it.kind {
            Type::Image => {
                let (png, px) = s.image(id).and_then(|p| decode(&p, 0).map(|d| (p, d.0))).ok_or(t("Não foi possível abrir esta imagem.", "Couldn't open this image.", "No se pudo abrir esta imagen."))?;
                vec![(format(w!("PNG")), png), (CF_DIB.0 as u32, dib24(&px))]
            }
            Type::Files => {
                let list = drop_files(&it.text).ok_or(t("O arquivo não está mais nesse lugar.", "The file is no longer there.", "El archivo ya no está en ese lugar."))?;
                vec![(CF_HDROP.0 as u32, list), (format(CFSTR_PREFERREDDROPEFFECT), as_bytes(&DROPEFFECT_COPY.0).to_vec())] // sempre cópia: colar nunca move o original
            }
            _ => vec![(CF_UNICODETEXT.0 as u32, bytes16(&it.text).into_iter().chain([0, 0]).collect())],
        })
    })?;
    if !put(&data) { return Err(t("Outro programa está usando a área de transferência. Tente de novo.", "Another program is using the clipboard. Try again.", "Otro programa está usando el portapapeles. Inténtalo de nuevo.")); }
    let seq = unsafe { GetClipboardSequenceNumber() };
    engine(|e| e.own = seq);
    store(|s| if let Some(i) = s.items.iter().position(|i| i.id == id) { s.items[..=i].rotate_right(1); s.items[0].when = now(); }); // volta para o topo
    changed(false);
    Ok(())
}

// ---------- janela ----------
#[derive(Default)]
struct Ui {
    surf: Surface, an: Anim, hits: Vec<(i32, Rect)>,
    /// Ids na ordem da tela.
    shown: Vec<u32>,
    thumbs: HashMap<u32, Option<ID2D1Bitmap>>,
    query: Vec<u16>, msg: &'static str,
    /// 0 = tudo; 1.. = tipo.
    hot: i32, kind: i32,
    /// Linha escolhida pelo teclado.
    sel: i32,
    /// Depois de fixar, a escolha acompanha o item.
    follow: Option<u32>,
    scroll: f32, page: f32,
    /// Confirmando "Apagar tudo".
    ask: bool,
    reveal: bool, closing: bool, down: bool, mouse: Option<POINT>,
}
const CLOSE: i32 = 1;
const SEARCH: i32 = 2;
const CLEAR: i32 = 3;
const CLEAR_YES: i32 = 4;
const CLEAR_NO: i32 = 5;
const TURN_ON: i32 = 6;
const TYPE0: i32 = 10;
const ROW0: i32 = 1000;
const PIN0: i32 = 2000;
const DEL0: i32 = 3000;
const OPEN_KEY: i32 = 0x3000;
const T_BLINK: usize = 1;
const ROW_H: f32 = 58.0;
const TYPES: [Type; 5] = [Type::Text, Type::Link, Type::Color, Type::Image, Type::Files];

/// Redesenha a janela do histórico, se estiver aberta.
pub fn repaint() { if let Some(h) = WND.get() { win::invalidate(h); } }
fn when_text(at: u64) -> String {
    let min = now().saturating_sub(at) / 600_000_000;
    match min {
        0 => t("agora", "now", "ahora").into(),
        1..60 => tf!(("há {} min", "{} min ago", "hace {} min"), min),
        60..1440 => tf!(("há {} h", "{} h ago", "hace {} h"), min / 60),
        _ => {
            let (f, mut l, mut s) = (FILETIME { dwLowDateTime: at as u32, dwHighDateTime: (at >> 32) as u32 }, FILETIME::default(), SYSTEMTIME::default());
            unsafe { let _ = FileTimeToLocalFileTime(&f, &mut l); let _ = FileTimeToSystemTime(&l, &mut s); }
            format!("{:02}/{:02} {:02}:{:02}", s.wDay, s.wMonth, s.wHour, s.wMinute)
        }
    }
}
/// O item numa linha.
fn title(it: &Item) -> String {
    match it.kind {
        Type::Image => format!("{} {} × {}", t("Imagem", "Image", "Imagen"), it.w, it.h),
        Type::Files => {
            let s = String::from_utf16_lossy(&it.text);
            let (first, n) = (s.lines().next().unwrap_or_default(), s.matches('\n').count());
            let name = first.rsplit('\\').next().unwrap_or_default();
            if n > 0 { format!("{name}  +{n}") } else { name.into() }
        }
        _ => {
            let (s, mut out, mut n) = (String::from_utf16_lossy(&it.text[..it.text.len().min(2000)]), String::new(), 0);
            for c in s.trim().chars() {
                if n >= 200 { break; }
                if c <= ' ' { if out.is_empty() || out.ends_with(' ') { continue; } out.push(' '); } else { out.push(c); }
                n += c.len_utf16();
            }
            out
        }
    }
}
const ICONS: [&str; 5] = ["M4 7V4h16v3M9 20h6M12 4v16", "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71", "",
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2M21 15l-5-5L5 21", "M13 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9zM13 2v7h7"];
const PIN: &str = "M12 17v5M9 10.76V4h6v6.76l3 3.24v3H6v-3z";
const TRASH: &str = "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2";
const LENS: &str = "M19 11a8 8 0 1 1-16 0a8 8 0 1 1 16 0M21 21l-4.35-4.35";

fn close(h: HWND) {
    if UI.with_borrow(|u| u.closing) { return; }
    if !win::visible(h) || unsafe { IsIconic(h) }.as_bool() { unsafe { let _ = DestroyWindow(h); } return; }
    UI.with_borrow_mut(|u| u.closing = true);
    win::invalidate(h);
}

/// false: acabou a animação de fechar.
fn paint(h: HWND, ui: &mut Ui, st: &mut Store, th: &Theme, on: bool) -> bool {
    let Some(rt) = ui.surf.begin(h) else { return true };
    let (s, sz) = (win::scale(h), unsafe { rt.GetSize() });
    let (w, hh, x, right) = (sz.width, sz.height, 24.0 * s, sz.width - 24.0 * s);
    unsafe { rt.Clear(Some(&th.tint)); }
    backdrop(&rt, th, w, hh);
    ui.an.frame();
    let k = ui.an.get(OPEN_KEY, if ui.closing { 0.0 } else { 1.0 }, if ui.closing { 150.0 } else { 220.0 }, ui.closing, false);
    if ui.closing && k <= 0.001 { let _ = ui.surf.end(); return false; }
    let sc = if ui.an.reduced { 1.0 } else { 0.98 + 0.02 * k };
    let layer = k < 0.999;
    unsafe {
        rt.SetTransform(&Matrix3x2::scale_around(sc, sc, Vector2 { X: w / 2.0, Y: hh / 2.0 }));
        if layer { rt.PushLayer(&D2D1_LAYER_PARAMETERS { contentBounds: rect(-1e7, -1e7, 1e7, 1e7), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: k, ..Default::default() }, None); }
    }
    let Ui { an, hits, shown, thumbs, query, msg, hot, kind, sel, follow, scroll, page, ask, reveal, down, mouse, surf, .. } = ui;
    let m = mouse.unwrap_or(POINT { x: -100_000, y: -100_000 });
    if let Ok(p) = Painter::new(&rt, th, s) {
        let mut p = p.with_anim(an).with_mouse(m.x as f32, m.y as f32, *down);
        let (acc, on_acc, danger) = (accent_of(th), on_accent_of(th), rgb(0xFF453A));
        let tone = |light: f32, dark: f32| if th.dark { rgba(0xFFFFFF, light) } else { rgba(0, dark) };
        let (field, hov) = (tone(0.06, 0.045), tone(0.08, 0.05));
        hits.clear();
        let mut hit = |id: i32, r: Rect| { hits.push((id, r)); *hot == id };

        // topo: título, apagar tudo e fechar
        let mut y = 20.0 * s;
        p.text(t("Área de transferência", "Clipboard", "Portapapeles"), rect(x, y, right - 170.0 * s, y + 34.0 * s), 20.0, th.text, SEMI_BOLD, LEFT);
        let r = rect(right - 34.0 * s, y, right, y + 34.0 * s);
        if hit(CLOSE, r) { p.fill(r, 10.0 * s, hov); }
        p.feather_icon("x", r, 16.0, th.text2);
        if !st.items.is_empty() && !*ask {
            let r = rect(right - 152.0 * s, y, right - 44.0 * s, y + 34.0 * s);
            p.pill(r, t("Apagar tudo", "Delete all", "Borrar todo"), hit(CLEAR, r), false, CLEAR);
        }
        y += 48.0 * s;
        if *ask { // confirmação no lugar da busca e dos filtros
            let q = tf!(("Apagar os {} itens, inclusive os fixados? Não dá para desfazer.", "Delete all {} items, including pinned ones? This can't be undone.", "¿Borrar los {} elementos, incluidos los fijados? No se puede deshacer."), st.items.len());
            p.fill(rect(x, y, right, y + 84.0 * s), 12.0 * s, field);
            p.text(&q, rect(x + 14.0 * s, y + 6.0 * s, right - 14.0 * s, y + 40.0 * s), 13.0, th.text, NORMAL, LEFT);
            let r = rect(right - 248.0 * s, y + 42.0 * s, right - 132.0 * s, y + 74.0 * s);
            p.pill(r, t("Cancelar", "Cancel", "Cancelar"), hit(CLEAR_NO, r), false, CLEAR_NO);
            let r = rect(right - 124.0 * s, y + 42.0 * s, right - 12.0 * s, y + 74.0 * s);
            p.pill(r, t("Apagar tudo", "Delete all", "Borrar todo"), hit(CLEAR_YES, r), true, CLEAR_YES);
        } else {
            let r = rect(x, y, right, y + 38.0 * s);
            hit(SEARCH, r);
            p.fill(r, 10.0 * s, field); p.stroke(r, 10.0 * s, acc, 1.2 * s);
            p.feather(LENS, rect(x + 10.0 * s, y, x + 32.0 * s, y + 38.0 * s), 15.0, th.text2, 2.0);
            let (tr, q) = (rect(x + 40.0 * s, y, right - 12.0 * s, y + 38.0 * s), String::from_utf16_lossy(query));
            if q.is_empty() { p.text(t("Buscar no histórico", "Search the history", "Buscar en el historial"), rect(tr.left + 3.0 * s, tr.top, tr.right, tr.bottom), 13.5, th.text2, NORMAL, LEFT); } else { p.text(&q, tr, 13.5, th.text, NORMAL, LEFT); }
            if unsafe { GetTickCount() } / 530 % 2 == 0 {
                let cx = tr.right.min(tr.left + if q.is_empty() { 0.0 } else { p.measure(&q, 13.5, NORMAL) } + s);
                p.fill(rect(cx, y + 10.0 * s, cx + 1.4 * s, y + 28.0 * s), 0.0, acc);
            }
            let names = [t("Tudo", "All", "Todo"), t("Texto", "Text", "Texto"), t("Links", "Links", "Enlaces"), t("Cores", "Colors", "Colores"), t("Imagens", "Images", "Imágenes"), t("Arquivos", "Files", "Archivos")];
            let mut cx = x;
            for (i, name) in (0..).zip(names) {
                let w = p.measure(name, 12.5, SEMI_BOLD) + 24.0 * s;
                let r = rect(cx, y + 50.0 * s, cx + w, y + 80.0 * s);
                let (on, hh) = (*kind == i, hit(TYPE0 + i, r));
                p.fill(r, 10.0 * s, if on { acc } else if hh { hov } else { field });
                p.text(name, r, 12.5, if on { on_acc } else { th.text2 }, SEMI_BOLD, CENTER);
                cx += w + 6.0 * s;
            }
        }
        y += 94.0 * s;

        // lista
        let (top, bottom, rh) = (y, hh - 40.0 * s, ROW_H * s);
        let view = st.view((*kind > 0).then(|| TYPES[*kind as usize - 1]), &String::from_utf16_lossy(query));
        *shown = view.iter().map(|i| st.items[*i].id).collect();
        let n = view.len() as i32;
        if let Some(i) = follow.take().and_then(|f| shown.iter().position(|x| *x == f)) { (*sel, *reveal) = (i as i32, true); }
        *sel = (*sel).min(n - 1).max(0);
        *page = bottom - top;
        let max = (n as f32 * rh - *page).max(0.0);
        if std::mem::take(reveal) { *scroll = scroll.min(*sel as f32 * rh).max((*sel + 1) as f32 * rh - *page); }
        *scroll = scroll.clamp(0.0, max);
        unsafe { rt.PushAxisAlignedClip(&rect(0.0, top, w, bottom), D2D1_ANTIALIAS_MODE_ALIASED); }
        for i in (*scroll / rh) as i32..n {
            let ry = top + i as f32 * rh - *scroll;
            if ry >= bottom { break; }
            let it = &st.items[view[i as usize]];
            let row = rect(x - 8.0 * s, ry + 2.0 * s, right + 8.0 * s, ry + rh - 2.0 * s);
            let vis = rect(row.left, row.top.max(top), row.right, row.bottom.min(bottom));
            let (cy, over) = ((row.top + row.bottom) / 2.0, p.over(&vis));
            let del = rect(row.right - 40.0 * s, cy - 15.0 * s, row.right - 10.0 * s, cy + 15.0 * s);
            let pin = rect(del.left - 32.0 * s, del.top, del.left - 2.0 * s, del.bottom);
            hit(ROW0 + i, vis);
            if i == *sel { p.fill(row, 12.0 * s, tone(0.10, 0.07)); } else if over { p.fill(row, 12.0 * s, hov); }
            let b = rect(row.left + 8.0 * s, cy - 19.0 * s, row.left + 46.0 * s, cy + 19.0 * s);
            if let Some(c) = (it.kind == Type::Color).then(|| hex_color(String::from_utf16_lossy(&it.text).trim())).flatten() { p.fill(b, 9.0 * s, rgb(c)); p.stroke(b, 9.0 * s, tone(0.18, 0.14), s); } else {
                p.fill(b, 9.0 * s, field);
                let bmp = if it.kind == Type::Image { thumbs.entry(it.id).or_insert_with(|| {
                    let px = decode(&it.thumb, 0)?.0;
                    let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: px.w, height: px.h }, Some(px.bgra.as_ptr() as _), px.w * 4, &props) }.ok()
                }).as_ref() } else { None };
                if let Some(bmp) = bmp {
                    let (bs, bw, mx) = (unsafe { bmp.GetSize() }, b.right - b.left - 4.0 * s, (b.left + b.right) / 2.0);
                    let k = (bw / bs.width).min(bw / bs.height);
                    let (w2, h2) = (bs.width * k / 2.0, bs.height * k / 2.0);
                    unsafe { rt.DrawBitmap(bmp, Some(&rect(mx - w2, cy - h2, mx + w2, cy + h2)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
                } else { p.feather(ICONS[it.kind as usize], b, 17.0, th.text2, 1.7); }
            }
            let (tx, tr) = (b.right + 12.0 * s, pin.left - 8.0 * s);
            p.text(&title(it), rect(tx, cy - 20.0 * s, tr, cy + s), 13.5, th.text, NORMAL, LEFT);
            let sub = if it.app.is_empty() { when_text(it.when) } else { format!("{} · {}", it.app, when_text(it.when)) };
            p.text(&sub, rect(tx, cy + s, tr, cy + 19.0 * s), 12.0, th.text2, NORMAL, LEFT);
            let active = over || i == *sel;
            let inside = |r: &Rect| r.top >= top && r.bottom <= bottom;
            if active || it.pin {
                if inside(&pin) && hit(PIN0 + i, pin) { p.fill(pin, 9.0 * s, hov); }
                p.feather(PIN, pin, 15.0, if it.pin { acc } else { th.text2 }, if it.pin { 2.2 } else { 1.7 });
            }
            if active {
                let hh = inside(&del) && hit(DEL0 + i, del);
                if hh { p.fill(del, 9.0 * s, hov); }
                p.feather(TRASH, del, 15.0, if hh { danger } else { th.text2 }, 1.7);
            }
        }
        unsafe { rt.PopAxisAlignedClip(); }
        if n == 0 {
            let msg = if !st.items.is_empty() { t("Nada encontrado.", "Nothing found.", "Nada encontrado.") } else if on { t("Nada aqui ainda. Copie algo e ele aparece nesta lista.", "Nothing here yet. Copy something and it shows up here.", "Aún no hay nada. Copia algo y aparecerá aquí.") }
                else { t("O histórico está desligado e vazio.", "The history is off and empty.", "El historial está apagado y vacío.") };
            p.text(msg, rect(x, top + 40.0 * s, right, top + 64.0 * s), 13.5, th.text2, NORMAL, CENTER);
        }
        if max > 0.0 { p.scroll_bar(rect(w - 10.0 * s, top, w - 6.0 * s, bottom), *scroll / max, *page / (n as f32 * rh)); }

        // rodapé: erro, aviso de desligado ou as teclas
        let fr = rect(x, bottom, right, hh - 4.0 * s);
        if !msg.is_empty() { p.text(msg, fr, 12.5, danger, SEMI_BOLD, LEFT); } else if !on {
            let r = rect(right - 76.0 * s, bottom + 5.0 * s, right, bottom + 33.0 * s);
            p.text(t("Desligado: o que você copiar agora não entra.", "Off: what you copy now isn't saved.", "Apagado: lo que copies ahora no se guarda."), rect(x, bottom, r.left - 8.0 * s, hh - 4.0 * s), 12.0, th.text2, NORMAL, LEFT);
            p.pill(r, t("Ligar", "Turn on", "Activar"), hit(TURN_ON, r), true, TURN_ON);
        } else if st.pinned() >= MAX_ITEMS {
            p.text(t("200 itens fixados: solte ou apague um para guardar os novos.", "200 pinned items: unpin or delete one to save new ones.", "200 elementos fijados: suelta o borra uno para guardar los nuevos."), fr, 12.0, danger, NORMAL, LEFT);
        } else {
            p.text(t("Enter copia · Ctrl+P fixa · Delete apaga", "Enter copies · Ctrl+P pins · Delete removes", "Enter copia · Ctrl+P fija · Supr borra"), fr, 12.0, th.text2, NORMAL, LEFT);
            p.text(&tf!(("{} de {}", "{} of {}", "{} de {}"), st.items.len(), MAX_ITEMS), fr, 12.0, th.text2, NORMAL, RIGHT);
        }
        if th.neon { p.window_frame(rect(0.0, 0.0, w, hh), if th.glass { 8.0 } else { 20.0 } * s); }
    }
    unsafe { if layer { rt.PopLayer(); } rt.SetTransform(&Matrix3x2::identity()); }
    if !surf.end() { thumbs.clear(); win::invalidate(h); }
    an.pump(h);
    true
}

fn action(h: HWND, id: i32) {
    let at = |i: i32| UI.with_borrow(|u| usize::try_from(i).ok().and_then(|i| u.shown.get(i).copied()));
    let ui = |f: &mut dyn FnMut(&mut Ui)| UI.with_borrow_mut(|u| f(u));
    ui(&mut |u| u.msg = "");
    match id {
        CLOSE => close(h),
        CLEAR => { let some = store(|s| !s.items.is_empty()); ui(&mut |u| u.ask = some); }
        CLEAR_NO => ui(&mut |u| u.ask = false),
        CLEAR_YES => { ui(&mut |u| { u.ask = false; u.thumbs.clear(); }); engine(|e| e.gen += 1); store(|s| s.clear()); changed(true); }
        TURN_ON => { write_bool("ClipOn", true); sync(); if let Some(w) = settings::window() { win::invalidate(w); } }
        _ if (TYPE0..TYPE0 + 6).contains(&id) => ui(&mut |u| (u.kind, u.sel, u.scroll) = (id - TYPE0, 0, 0.0)),
        _ if id >= DEL0 => if let Some(i) = at(id - DEL0) { ui(&mut |u| { u.thumbs.remove(&i); }); store(|s| s.remove(i)); changed(true); },
        _ if id >= PIN0 => if let Some(i) = at(id - PIN0) {
            ui(&mut |u| if u.sel == id - PIN0 { u.follow = Some(i); });
            store(|s| if let Some(on) = s.find(i).map(|x| x.pin) { s.pin(i, !on); });
            changed(true);
        },
        _ if id >= ROW0 => {
            ui(&mut |u| u.sel = id - ROW0);
            if let Some(i) = at(id - ROW0) { match copy(i) { Ok(()) => close(h), Err(e) => ui(&mut |u| u.msg = e) } }
        }
        _ => {}
    }
}
fn find(p: POINT) -> i32 { UI.with_borrow(|u| u.hits.iter().rev().find(|x| hit(&x.1, p)).map_or(0, |x| x.0)) }
fn key(h: HWND, k: VIRTUAL_KEY) {
    let ui = |f: &mut dyn FnMut(&mut Ui)| UI.with_borrow_mut(|u| f(u));
    let (ask, empty, page, sel) = UI.with_borrow(|u| (u.ask, u.query.is_empty(), u.page, u.sel));
    let step = ((page / (ROW_H * win::scale(h))) as i32 - 1).max(1);
    let go = |d: i32| UI.with_borrow_mut(|u| { u.sel += d; u.reveal = true; });
    match k {
        VK_ESCAPE => if ask { ui(&mut |u| u.ask = false) } else if !empty { ui(&mut |u| u.query.clear()) } else { close(h) },
        _ if ask => return, // apagar tudo só com clique: um Enter distraído não apaga
        VK_RETURN => action(h, ROW0 + sel),
        VK_DELETE => action(h, DEL0 + sel),
        VK_DOWN => go(1), VK_UP => go(-1), VK_NEXT => go(step), VK_PRIOR => go(-step),
        VK_TAB => { let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0; ui(&mut |u| (u.kind, u.sel, u.scroll) = ((u.kind + if back { 5 } else { 1 }) % 6, 0, 0.0)); }
        _ => return,
    }
    repaint();
}
fn typed(h: HWND, c: u16) {
    if UI.with_borrow(|u| u.ask) { return; }
    if c == 16 { action(h, PIN0 + UI.with_borrow(|u| u.sel)); return repaint(); } // Ctrl+P
    UI.with_borrow_mut(|u| {
        match c {
            8 => { if u.query.pop().is_some_and(|c| (0xDC00..0xE000).contains(&c)) { u.query.pop(); } } // emoji sai inteiro
            32.. if c != 127 && u.query.len() < 100 => u.query.push(c),
            _ => return,
        }
        (u.sel, u.scroll, u.msg) = (0, 0.0, "");
    });
    repaint();
}
struct History;
impl Window for History {
    const CLASS: PCWSTR = w!("VizuClipWnd");
    const ARROW: bool = true;
    const ICON: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_NCHITTEST => {
                let mut p = win::point(lp);
                unsafe { let _ = ScreenToClient(h, &mut p); }
                return Some(LRESULT(if (p.y as f32) < 62.0 * win::scale(h) && find(p) == 0 { HTCAPTION } else { HTCLIENT } as isize));
            }
            WM_MOUSEMOVE => {
                let p = win::point(lp);
                let hot = find(p);
                UI.with_borrow_mut(|u| (u.mouse, u.hot) = (Some(p), hot));
                win::invalidate(h);
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
            }
            WM_MOUSELEAVE => { UI.with_borrow_mut(|u| (u.hot, u.mouse, u.down) = (0, None, false)); win::invalidate(h); }
            WM_SETCURSOR if win::lo(lp.0) == HTCLIENT => { win::set_cursor(match UI.with_borrow(|u| u.hot) { 0 => IDC_ARROW, SEARCH => IDC_IBEAM, _ => IDC_HAND }); return Some(LRESULT(1)); }
            WM_LBUTTONDOWN => { UI.with_borrow_mut(|u| u.down = true); win::invalidate(h); }
            WM_LBUTTONUP => {
                let ok = UI.with_borrow_mut(|u| std::mem::take(&mut u.down) && !u.closing);
                let id = find(win::point(lp));
                if ok && id != 0 { action(h, id); }
                repaint();
            }
            WM_MOUSEWHEEL => { let d = win::hi(wp.0 as isize) as i16 as f32 / 120.0 * ROW_H * 2.0 * win::scale(h); UI.with_borrow_mut(|u| u.scroll -= d); win::invalidate(h); }
            WM_CHAR => typed(h, wp.0 as u16),
            WM_KEYDOWN => key(h, VIRTUAL_KEY(wp.0 as u16)),
            WM_TIMER => { if wp.0 == ANIM_TICK { win::kill_timer(h, ANIM_TICK); } win::invalidate(h); } // cursor da busca e "há 2 min"
            WM_SIZE => UI.with_borrow_mut(|u| u.surf.resize(win::lo(lp.0), win::hi(lp.0))),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => return win::paint(h, || {
                let (th, on) = (app::theme(), on());
                if !store(|st| UI.with_borrow_mut(|u| paint(h, u, st, &th, on))) { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(1), LPARAM(0)); } }
            }),
            WM_CLOSE => if wp.0 == 1 { unsafe { let _ = DestroyWindow(h); } } else { close(h); },
            WM_DESTROY => { WND.set(None); UI.with_borrow_mut(|u| { u.surf.release(); *u = Ui::default(); }); }
            _ => return None,
        }
        HANDLED
    }
}
pub fn open() -> Res<()> {
    if lite() { return Ok(()); }
    if let Some(h) = WND.get() { unsafe { let _ = ShowWindow(h, SW_RESTORE); let _ = SetForegroundWindow(h); } return Ok(()); }
    let mon = unsafe { MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST) };
    let r = win::monitor_info(mon).rcWork;
    let (mut dx, mut dy) = (96, 96);
    unsafe { let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); }
    let s = dx as f32 / 96.0;
    let (w, hh) = (((560.0 * s) as i32).min(r.right - r.left), ((640.0 * s) as i32).min(r.bottom - r.top - 40));
    let h = win::create::<History>(WS_EX_APPWINDOW, t("Área de transferência — Vizu", "Clipboard — Vizu", "Portapapeles — Vizu"), WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
        Place::new((r.left + r.right - w) / 2, (r.top + r.bottom - hh) / 2, w, hh), None)?;
    WND.set(Some(h));
    enable_glass(h, app::theme().dark);
    UI.with_borrow_mut(|u| u.an.start(OPEN_KEY, 0.0, 1.0, 220.0, false));
    unsafe { let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); }
    win::timer(h, T_BLINK, 530);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(kind: Type, s: &str) -> Item { Item { kind, text: s.encode_utf16().collect(), w: 30, h: 20, ..Default::default() } }
    #[test]
    fn titulo_numa_linha() {
        assert_eq!(title(&item(Type::Text, "  a\r\n\t b   c ")), "a b c");
        assert_eq!(title(&item(Type::Text, &"x".repeat(5000))).len(), 200);
        assert_eq!(title(&item(Type::Files, "C:\\a\\b.png\nC:\\c.txt\nD:\\d")), "b.png  +2");
        assert!(title(&item(Type::Image, "")).ends_with("30 × 20"));
    }
    #[test]
    fn quando() {
        const MIN: u64 = 600_000_000;
        assert_eq!(when_text(now() + 9 * MIN), t("agora", "now", "ahora"));
        assert!(when_text(now() - 5 * MIN).contains('5') && when_text(now() - 125 * MIN).contains('2'));
        assert_eq!(when_text(now() - 3000 * MIN).len(), 11);
    }
    #[test]
    fn dib_sobre_branco_de_baixo_para_cima() {
        let px = Pixels { w: 1, h: 2, bgra: vec![10, 20, 30, 255, 0, 0, 0, 0] };
        let d = dib24(&px);
        assert_eq!((d.len(), &d[40..]), (48, &[255, 255, 255, 0, 10, 20, 30, 0][..]));
    }
    #[test]
    fn colar_arquivos_so_os_que_existem() {
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let u = |s: String| s.encode_utf16().collect::<Vec<_>>();
        assert!(drop_files(&u("C:\\nao-existe-1".into())).is_none());
        let b = drop_files(&u(format!("C:\\nao-existe-1\n{me}"))).unwrap();
        assert_eq!(b[size_of::<DROPFILES>()..], bytes16(&u(format!("{me}\0\0"))));
    }
}

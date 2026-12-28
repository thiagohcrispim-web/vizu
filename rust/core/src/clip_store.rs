// clip_store.rs - histórico da área de transferência: o que pode entrar, limites, busca e gravação cifrada (ClipStore.h).
// Sem janela e sem ler a área de transferência (isso fica em app/clipboard.rs). Nada sai deste PC: a lista e cada imagem são
// gravadas com a DPAPI (sealed.rs), e só este usuário do Windows consegue abrir. O formato do arquivo é o mesmo do C++.
use crate::{canvas::{wic, PBGRA32}, sealed, text::{hs, lower}};
use std::{fs, mem::size_of, path::{Path, PathBuf}};
use windows::{core::PCWSTR, Win32::{
    Foundation::LPARAM, Globalization::*, Graphics::{Gdi::{BITMAPFILEHEADER, BITMAPINFOHEADER, BI_BITFIELDS}, Imaging::*},
    System::{Com::*, SystemInformation::GetSystemTimeAsFileTime}, UI::Shell::{SHCreateMemStream, StrStrIW}}};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum Type { #[default] Text, Link, Color, Image, Files }
impl Type { fn from_id(v: u32) -> Option<Self> { Some(match v { 0 => Self::Text, 1 => Self::Link, 2 => Self::Color, 3 => Self::Image, 4 => Self::Files, _ => return None }) } }
pub const MAX_ITEMS: usize = 200;
/// Letras (UTF-16) num item; texto maior não entra (cortar estragaria o colar).
pub const MAX_TEXT: usize = 256 * 1024;
/// Letras na lista toda.
pub const MAX_TEXT_TOTAL: usize = 8 * 1024 * 1024;
/// Imagem ainda crua, como o outro programa entregou.
pub const MAX_RAW: usize = 128 << 20;
/// Imagem já em PNG.
pub const MAX_IMAGE: usize = 10 << 20;
/// Todas as imagens guardadas.
pub const MAX_IMAGES: u64 = 200 << 20;
pub const THUMB: u32 = 96;

#[derive(Debug, Clone, Default)]
pub struct Item {
    pub id: u32,
    pub kind: Type,
    pub pin: bool,
    /// FILETIME.
    pub when: u64,
    /// Texto, link, cor ou um caminho por linha. UTF-16 cru: colar devolve exatamente o que foi copiado.
    pub text: Vec<u16>,
    /// Programa de onde veio, sem ".exe".
    pub app: String,
    /// Imagens: para reconhecer a repetida.
    pub hash: u64,
    pub w: u32, pub h: u32, pub bytes: u32,
    /// Imagens: miniatura em PNG.
    pub thumb: Vec<u8>,
}

// ---------- privacidade ----------

/// O que o programa de origem marcou junto do conteúdo.
#[derive(Debug, Clone, Copy, Default)]
pub struct Marks {
    /// ExcludeClipboardContentFromMonitorProcessing (basta existir).
    pub exclude: bool,
    /// "Clipboard Viewer Ignore", a marca antiga dos gerenciadores de senha.
    pub viewer_ignore: bool,
    /// CanIncludeInClipboardHistory, se existir (0 = não guardar).
    pub history: Option<u32>,
}
pub fn may_store(m: &Marks) -> bool { !m.exclude && !m.viewer_ignore && m.history != Some(0) }

/// "C:\x\KeePass.exe" -> "KeePass"
pub fn stem(exe: &str) -> &str {
    let s = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    match s.len().checked_sub(4) { Some(n) if n > 0 && s.is_char_boundary(n) && s[n..].eq_ignore_ascii_case(".exe") => &s[..n], _ => s }
}
/// Sempre ignorados.
pub const IGNORED: [&str; 4] = ["KeePass", "KeePassXC", "1Password", "Bitwarden"];
/// "a.exe; b" -> a, b
pub fn split_apps(list: &str) -> impl Iterator<Item = &str> { list.split([';', ',', '\r', '\n']).map(|s| stem(s.trim_matches([' ', '\t', '"']))).filter(|s| !s.is_empty()) }
/// Os quatro da lista valem também para os auxiliares ("1Password-BrowserSupport"); os da pessoa, pelo nome exato.
pub fn ignored(exe: &str, extra: &str) -> bool {
    let s = lower(stem(exe));
    !s.is_empty() && (IGNORED.iter().any(|k| s.starts_with(&lower(k))) || split_apps(extra).any(|e| s == lower(e)))
}
/// De onde veio: o dono da cópia e o programa da frente não podem estar na lista. Dono que não deu para identificar não entra.
pub fn source_ok(has_owner: bool, owner: &str, front: &str, extra: &str) -> bool {
    !(if has_owner { owner } else { front }).is_empty() && !ignored(owner, extra) && !ignored(front, extra)
}

// ---------- tipo do texto ----------

const BLANK: [char; 4] = [' ', '\t', '\r', '\n'];
/// "#F63", "#FF6633", "#FF6633CC" ou "FF6633" (sem #, só com letra e número juntos: "123456" é número e "facade" é palavra).
pub fn hex_color(t: &str) -> Option<u32> {
    let (sharp, h) = t.strip_prefix('#').map_or((false, t), |h| (true, h));
    if !(h.len() == 6 || (sharp && matches!(h.len(), 3 | 8))) || !h.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
    if !sharp && !(h.bytes().any(|c| c.is_ascii_digit()) && h.bytes().any(|c| c.is_ascii_alphabetic())) { return None; }
    let full = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h[..6].to_string() };
    u32::from_str_radix(&full, 16).ok()
}
pub fn type_of(text: &str) -> Type {
    let t = text.trim_matches(BLANK);
    if hex_color(t).is_some() { return Type::Color; }
    if t.encode_utf16().count() <= 4096 && !t.contains(BLANK) {
        let l = lower(t);
        if ["https://", "http://", "www.", "mailto:"].iter().any(|p| l.starts_with(p) && l.len() > p.len()) { return Type::Link; }
    }
    Type::Text
}
/// O link secreto do Google Agenda abre a agenda inteira: vale como senha e não entra no histórico.
pub fn secret_link(text: &str) -> bool { let l = lower(text); l.contains("calendar.google.com/calendar/ical/") && l.contains("/private-") }
fn hash(p: &[u8]) -> u64 { p.iter().fold(1469598103934665603, |h, c| (h ^ *c as u64).wrapping_mul(1099511628211)) } // FNV-1a
/// Agora, em FILETIME.
pub fn now() -> u64 { let f = unsafe { GetSystemTimeAsFileTime() }; (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64 }

// ---------- a lista ----------

const MAGIC: u32 = 0x314C4356; // "VCL1"
#[derive(Default)]
pub struct Store {
    /// O mais novo primeiro.
    pub items: Vec<Item>,
    dir: PathBuf,
    last: u32,
}
impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> Self { Self { dir: folder.into(), ..Default::default() } }
    fn list_path(&self) -> PathBuf { self.dir.join("lista.dat") }
    fn image_path(&self, id: u32) -> PathBuf { self.dir.join(format!("{id}.img")) }

    /// Guarda um item (`png`: a imagem, se for uma). Repetido volta para o topo e continua fixado. false = não entrou.
    pub fn add(&mut self, mut it: Item, png: Option<&[u8]>) -> bool {
        if it.kind == Type::Image {
            let Some(p) = png.filter(|p| !p.is_empty() && p.len() <= MAX_IMAGE) else { return false };
            it.bytes = p.len() as u32;
        } else if it.text.len() > MAX_TEXT || it.text.iter().all(|c| BLANK.contains(&(*c as u8 as char)) && *c < 128) { return false; }
        let same = |o: &Item| o.kind == it.kind && if it.kind == Type::Image { (o.hash, o.w, o.h) == (it.hash, it.w, it.h) } else { o.text == it.text };
        if let Some(i) = self.items.iter().position(same) {
            let old = self.items.remove(i);
            self.insert(Item { when: it.when, app: it.app, ..old });
            return true;
        }
        if self.pinned() >= MAX_ITEMS { return false; } // tudo fixado: não há o que tirar para dar lugar
        self.last += 1;
        it.id = self.last;
        if it.kind == Type::Image && !(self.make_dir() && sealed::write(&self.image_path(it.id), png.unwrap_or_default()).is_ok()) { return false; }
        self.insert(it);
        self.shrink();
        true
    }
    pub fn remove(&mut self, id: u32) { if let Some(i) = self.items.iter().position(|i| i.id == id) { self.take_out(i); } }
    pub fn clear(&mut self) { while !self.items.is_empty() { self.take_out(self.items.len() - 1); } }
    pub fn pin(&mut self, id: u32, on: bool) { if let Some(i) = self.items.iter_mut().find(|i| i.id == id) { i.pin = on; } }
    pub fn find(&self, id: u32) -> Option<&Item> { self.items.iter().find(|i| i.id == id) }
    pub fn pinned(&self) -> usize { self.items.iter().filter(|i| i.pin).count() }

    /// Índices do que aparece: fixados primeiro, depois do mais novo ao mais antigo. None = todos os tipos.
    pub fn view(&self, kind: Option<Type>, query: &str) -> Vec<usize> {
        let q: Vec<u16> = query.trim_matches(BLANK).encode_utf16().collect();
        let mut v: Vec<usize> = (0..self.items.len()).filter(|&i| kind.is_none_or(|k| k == self.items[i].kind) && found(&self.items[i], &q)).collect();
        v.sort_by_key(|&i| !self.items[i].pin);
        v
    }

    /// Lista vazia apaga o arquivo: "apagar tudo" não deixa nada para trás.
    pub fn save(&self) -> bool {
        if self.items.is_empty() { return fs::remove_file(self.list_path()).map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |_| true); }
        let mut b = vec![];
        for v in [MAGIC, self.last, self.items.len() as u32] { b.extend(v.to_le_bytes()); }
        for i in &self.items {
            for v in [i.id, i.kind as u32 | (i.pin as u32) << 8] { b.extend(v.to_le_bytes()); }
            for v in [i.when, i.hash] { b.extend(v.to_le_bytes()); }
            for v in [i.w, i.h, i.bytes, i.text.len() as u32 * 2] { b.extend(v.to_le_bytes()); }
            b.extend(i.text.iter().flat_map(|c| c.to_le_bytes()));
            b.extend((i.app.encode_utf16().count() as u32 * 2).to_le_bytes());
            b.extend(i.app.encode_utf16().flat_map(u16::to_le_bytes));
            b.extend((i.thumb.len() as u32).to_le_bytes());
            b.extend(&i.thumb);
        }
        let ok = self.make_dir() && sealed::write(&self.list_path(), &b).is_ok();
        sealed::wipe(&mut b);
        ok
    }
    /// Arquivo estragado ou de outro usuário: começa vazio, sem cair (false).
    pub fn load(&mut self) -> bool {
        self.items.clear();
        self.last = 0;
        if !self.list_path().exists() { self.sweep(); return true; }
        let Ok(mut b) = sealed::read(&self.list_path()) else { self.last = self.highest_image(); return false };
        let got = self.parse(&b);
        sealed::wipe(&mut b);
        let Some((last, items)) = got else { self.last = self.highest_image(); return false };
        (self.last, self.items) = (last, items);
        self.sweep();
        true
    }
    fn parse(&self, b: &[u8]) -> Option<(u32, Vec<Item>)> {
        struct Read<'a>(&'a [u8]);
        impl<'a> Read<'a> {
            fn take(&mut self, n: usize) -> Option<&'a [u8]> { let (a, r) = self.0.split_at_checked(n)?; self.0 = r; Some(a) }
            fn u32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?)) }
            fn u64(&mut self) -> Option<u64> { Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?)) }
            fn bytes(&mut self) -> Option<&'a [u8]> { let n = self.u32()?; self.take(n as usize) }
            fn wide(&mut self) -> Option<Vec<u16>> { Some(self.bytes()?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()) }
        }
        let mut r = Read(b);
        if r.u32()? != MAGIC { return None; }
        let (last, n) = (r.u32()?, r.u32()?);
        if n as usize > MAX_ITEMS { return None; }
        let mut items = vec![];
        for _ in 0..n {
            let (id, t) = (r.u32()?, r.u32()?);
            let it = Item { id, kind: Type::from_id(t & 0xFF)?, pin: t & 0x100 != 0, when: r.u64()?, hash: r.u64()?, w: r.u32()?, h: r.u32()?, bytes: r.u32()?, text: r.wide()?, app: String::from_utf16_lossy(&r.wide()?), thumb: r.bytes()?.to_vec() };
            if id > last { return None; }
            if it.kind != Type::Image || self.image_path(id).exists() { items.push(it); }
        }
        Some((last, items))
    }
    pub fn image(&self, id: u32) -> Option<Vec<u8>> { sealed::read(&self.image_path(id)).ok() }

    fn insert(&mut self, it: Item) { // por hora: uma imagem fica pronta depois do texto copiado em seguida
        let i = self.items.iter().position(|o| o.when <= it.when).unwrap_or(self.items.len());
        self.items.insert(i, it);
    }
    fn make_dir(&self) -> bool { fs::create_dir(&self.dir).is_ok() || self.dir.is_dir() }
    fn take_out(&mut self, i: usize) { let it = self.items.remove(i); if it.kind == Type::Image { let _ = fs::remove_file(self.image_path(it.id)); } }
    /// Passou do limite: sai o mais antigo que não está fixado. O que acabou de entrar fica.
    fn shrink(&mut self) {
        loop {
            let (text, img) = self.items.iter().fold((0, 0), |(t, b), i| (t + i.text.len(), b + i.bytes as u64));
            let (many, long_text) = (self.items.len() > MAX_ITEMS, text > MAX_TEXT_TOTAL);
            if !many && !long_text && img <= MAX_IMAGES { return; }
            let out = |i: &Item| !i.pin && (many || (i.kind == Type::Image) != long_text);
            let Some(i) = (1..self.items.len()).rev().find(|&i| out(&self.items[i])) else { return }; // o 0 é o que acabou de entrar
            self.take_out(i);
        }
    }
    fn images(&self) -> Vec<(u32, PathBuf)> {
        let number = |p: &Path| p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok()).unwrap_or(0);
        fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("img"))).map(|p| (number(&p), p)).collect()
    }
    fn highest_image(&self) -> u32 { self.images().iter().map(|x| x.0).max().unwrap_or(0) }
    fn sweep(&self) { // imagem que não está mais na lista (o Vizu fechou no meio)
        for (id, p) in self.images() { if self.find(id).is_none() { let _ = fs::remove_file(p); } }
        let _ = fs::remove_file(self.dir.join("lista.dat.tmp"));
    }
}
fn found(it: &Item, q: &[u16]) -> bool {
    if q.is_empty() { return true; }
    let z = |s: &[u16]| s.iter().copied().chain([0]).collect::<Vec<u16>>();
    let (q0, text) = (z(q), z(&it.text));
    unsafe {
        let has = |s: PCWSTR| !StrStrIW(s, PCWSTR(q0.as_ptr())).is_null();
        if has(PCWSTR(text.as_ptr())) || has(PCWSTR(hs(&it.app).as_ptr())) { return true; }
        let n = it.text.len().min(4096); // sem acento ("acao" acha "ação"): só no começo, porque é lento
        n > 0 && FindNLSStringEx(PCWSTR::null(), FIND_FROMSTART | LINGUISTIC_IGNORECASE.0 | LINGUISTIC_IGNOREDIACRITIC.0, &it.text[..n], q, None, None, None, LPARAM(0)) >= 0
    }
}

// ---------- imagens (WIC; precisa de COM na thread) ----------

/// CF_DIB -> arquivo BMP na memória, para o WIC abrir. None = cabeçalho estranho.
pub fn dib_to_bmp(p: &[u8]) -> Option<Vec<u8>> {
    const HEAD: usize = size_of::<BITMAPINFOHEADER>();
    if p.len() < HEAD { return None; }
    let b = unsafe { std::ptr::read_unaligned(p.as_ptr() as *const BITMAPINFOHEADER) };
    let (size, used) = (b.biSize as usize, b.biClrUsed as usize);
    if size < HEAD || size > p.len() || used > 256 { return None; }
    let mut off = size;
    if size == HEAD && b.biCompression == BI_BITFIELDS.0 { off += 12; }
    off += if b.biBitCount <= 8 { if used > 0 { used } else { 1 << b.biBitCount } } else { used } * 4;
    if off >= p.len() { return None; }
    const FILE: usize = size_of::<BITMAPFILEHEADER>();
    let mut out = b"BM".to_vec();
    out.extend(((p.len() + FILE) as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(((off + FILE) as u32).to_le_bytes());
    out.extend(p);
    Some(out)
}
/// BGRA pré-multiplicado.
#[derive(Debug, Clone, Default)]
pub struct Pixels { pub w: u32, pub h: u32, pub bgra: Vec<u8> }
/// Abre PNG ou BMP; `max_side` > 0 reduz. Devolve também o tamanho original.
pub fn decode(data: &[u8], max_side: u32) -> Option<(Pixels, u32, u32)> {
    let open = || -> windows::core::Result<Option<(Pixels, u32, u32)>> { unsafe {
        let f = wic()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(data)?;
        let fr = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w0, mut h0) = (0, 0);
        fr.GetSize(&mut w0, &mut h0)?;
        if w0 == 0 || h0 == 0 || w0 as u64 * h0 as u64 > 100_000_000 { return Ok(None); }
        let (mut w, mut h, side) = (w0, h0, w0.max(h0));
        let cv = f.CreateFormatConverter()?;
        let go = |src: &IWICBitmapSource| cv.Initialize(src, &PBGRA32, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom);
        if max_side > 0 && side > max_side {
            let less = |v: u32| ((v as u64 * max_side as u64 / side as u64) as u32).max(1);
            (w, h) = (less(w0), less(h0));
            let sc = f.CreateBitmapScaler()?;
            sc.Initialize(&fr, w, h, WICBitmapInterpolationModeFant)?;
            go(&windows::core::Interface::cast(&sc)?)?;
        } else { go(&windows::core::Interface::cast(&fr)?)?; }
        let mut bgra = vec![0; w as usize * h as usize * 4];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Some((Pixels { w, h, bgra }, w0, h0)))
    } };
    open().ok().flatten()
}
pub fn to_png(p: &Pixels) -> Option<Vec<u8>> {
    let make = || -> windows::core::Result<Vec<u8>> { unsafe {
        let f = wic()?;
        let b = f.CreateBitmapFromMemory(p.w, p.h, &PBGRA32, p.w * 4, &p.bgra)?;
        let st = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&st, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        e.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or_else(windows::core::Error::empty)?;
        fr.Initialize(None)?;
        fr.WriteSource(&b, std::ptr::null())?;
        fr.Commit()?;
        e.Commit()?;
        let mut size = 0;
        st.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        st.Seek(0, STREAM_SEEK_SET, None)?;
        let (mut out, mut got) = (vec![0u8; size as usize], 0);
        st.Read(out.as_mut_ptr() as _, size as u32, Some(&mut got)).ok()?;
        out.truncate(got as usize);
        Ok(out)
    } };
    make().ok()
}
/// Prepara uma imagem copiada: tamanho e miniatura em `it`, e devolve o PNG para guardar. `raw` já é PNG ou BMP.
pub fn make_image(raw: &[u8], is_png: bool, it: &mut Item) -> Option<Vec<u8>> {
    if raw.is_empty() || raw.len() > MAX_RAW { return None; }
    let (small, png);
    if is_png {
        (small, it.w, it.h) = decode(raw, THUMB)?;
        png = raw.to_vec();
    } else {
        let full;
        (full, it.w, it.h) = decode(raw, 0)?;
        png = to_png(&full)?;
        small = decode(&png, THUMB)?.0;
    }
    (it.kind, it.hash) = (Type::Image, hash(raw));
    if png.len() > MAX_IMAGE { return None; }
    it.thumb = to_png(&small)?;
    Some(png)
}

/// Mesmos casos do tests/clip_tests.cpp.
#[cfg(test)]
mod tests {
    use super::*;
    fn text(t: &str) -> Item { Item { kind: type_of(t), text: t.encode_utf16().collect(), when: now(), app: "notepad".into(), ..Default::default() } }
    fn shown(i: &Item) -> String { crate::text::from_wide(&i.text) }
    fn has(v: &[u8], p: &[u8]) -> bool { v.windows(p.len()).any(|w| w == p) }
    struct Dir(PathBuf);
    impl Dir { fn new(n: &str) -> Self { let d = crate::text::temp_dir().join(format!("vizu-clip-{n}-{}", std::process::id())); let _ = fs::remove_dir_all(&d); Self(d) } }
    impl Drop for Dir { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn privacidade() {
        let m = Marks::default();
        assert!(may_store(&m) && !may_store(&Marks { exclude: true, ..m }) && !may_store(&Marks { viewer_ignore: true, ..m }));
        assert!(!may_store(&Marks { history: Some(0), ..m }) && may_store(&Marks { history: Some(1), ..m }));
        assert!(!may_store(&Marks { history: Some(1), exclude: true, ..m }), "a exclusão vence o 1");
        for e in [r"C:\Program Files\KeePass\KeePass.exe", "KEEPASSXC.EXE", "1Password.exe", "bitwarden.exe", "1Password-BrowserSupport.exe", "keepassxc-proxy.exe"] { assert!(ignored(e, ""), "{e}"); }
        for e in ["notepad.exe", "chrome.exe", "", "pass.exe"] { assert!(!ignored(e, ""), "{e}"); }
        assert!(ignored(r"C:\x\Banco.exe", " banco.exe ; \"Outro\"") && ignored("outro.EXE", "banco.exe;\"Outro\""), "app da pessoa, com e sem .exe");
        assert!(!ignored("bancodobrasil.exe", "banco"), "app da pessoa: nome exato");
        assert!(!ignored("notepad.exe", " ; ,"), "lista vazia não ignora tudo");
        assert!(source_ok(true, "notepad.exe", "explorer.exe", "") && source_ok(false, "", "notepad.exe", ""));
        assert!(!source_ok(true, "KeePassXC.exe", "chrome.exe", "") && !source_ok(true, "x.exe", "KeePass.exe", "") && !source_ok(false, "", "Bitwarden.exe", ""), "gerenciador como dono ou na frente não entra");
        assert!(!source_ok(true, "", "notepad.exe", "") && !source_ok(false, "", "", ""), "origem desconhecida não entra");
        assert!(secret_link("veja https://calendar.google.com/calendar/ical/eu%40gmail.com/private-0a1b/basic.ics") && !secret_link("https://calendar.google.com/calendar/u/0/r"));
        assert_eq!([stem(".exe"), stem("ação"), stem("C:/a/é.exe")], [".exe", "ação", "é"]);
    }
    #[test]
    fn tipos() {
        for c in ["#FF6633", "#f63", "#ff6633cc"] { assert_eq!((hex_color(c), type_of(c)), (Some(0xFF6633), Type::Color), "{c}"); }
        assert_eq!(type_of(" ff6633\r\n"), Type::Color);
        for t in ["123456", "facade", "#12345", "#gggggg", "veja https://a.com", "https://", "https://a.com\nhttps://b.com", "#ação1"] { assert_eq!(type_of(t), Type::Text, "{t}"); }
        for l in ["https://a.com/x?y=1", "WWW.a.com", "mailto:a@b.c"] { assert_eq!(type_of(l), Type::Link, "{l}"); }
    }
    #[test]
    fn limites() {
        let d = Dir::new("limites");
        let mut s = Store::new(&d.0);
        assert!(!s.add(text(" \r\n "), None) && !s.add(text(&"a".repeat(MAX_TEXT + 1)), None) && s.items.is_empty(), "em branco ou grande demais não entra nem cortado");
        assert!(s.add(text("primeiro"), None));
        let first = s.items[0].id;
        s.pin(first, true);
        for i in 0..250 { s.add(text(&format!("item {i}")), None); }
        assert_eq!((s.items.len(), shown(&s.items[0]), shown(&s.items[MAX_ITEMS - 2])), (MAX_ITEMS, "item 249".into(), "item 51".into()));
        assert!(s.find(first).is_some() && s.view(None, "")[0] == MAX_ITEMS - 1, "fixado não sai pelo limite e aparece primeiro");
        assert!(s.add(text("item 100"), None) && s.items.len() == MAX_ITEMS && shown(&s.items[0]) == "item 100", "repetido volta ao topo sem duplicar");
        assert!(s.add(text("primeiro"), None) && s.items[0].id == first && s.items[0].pin, "repetido continua fixado");
        for i in &mut s.items { i.pin = true; }
        assert!(!s.add(text("novo"), None) && s.items.len() == MAX_ITEMS, "200 fixados: não entra e nada some");
        s.items[5].pin = false;
        let loose = s.items[5].id;
        assert!(s.add(text("novo"), None) && s.items.len() == MAX_ITEMS && s.find(loose).is_none(), "sai só o que não está fixado");
        s.clear();
        for i in 0..40 { s.add(text(&format!("{i}{}", "x".repeat(MAX_TEXT - 10))), None); }
        assert!(s.items.iter().map(|i| i.text.len()).sum::<usize>() <= MAX_TEXT_TOTAL && s.items.len() > 20 && shown(&s.items[0]).starts_with("39"), "limite do texto todo");
    }
    #[test]
    fn busca() {
        let mut s = Store::new(Dir::new("busca").0.clone());
        for (i, t) in ["Reunião de criação", "#00FF88", "https://vizu.app", "Lista de compras"].iter().enumerate() { s.add(Item { when: 1000 + i as u64, ..text(t) }, None); }
        let n = |k, q: &str| s.view(k, q).len();
        assert_eq!((n(None, ""), n(Some(Type::Color), ""), n(Some(Type::Image), "")), (4, 1, 0));
        assert_eq!((n(None, "LISTA"), n(None, "criacao"), n(None, "notepad")), (1, 1, 4), "sem diferenciar maiúscula, sem acento e pelo programa");
        assert_eq!((n(Some(Type::Link), "lista"), n(None, "zzz")), (0, 0));
        s.remove(s.items[0].id);
        assert!(s.items.len() == 3 && shown(&s.items[0]) == "https://vizu.app");
        s.add(Item { when: s.items[0].when - 1, ..text("atrasado") }, None);
        assert!(shown(&s.items[0]) == "https://vizu.app" && s.items.len() == 4, "o que atrasou entra na ordem da cópia");
    }
    fn dib() -> Vec<u8> { // 24 bits, 300 x 20
        let mut d: Vec<u8> = [40u32, 300, 20, 1 | 24 << 16, windows::Win32::Graphics::Gdi::BI_RGB.0, 0, 0, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        d.extend(vec![0x40; 900 * 20]);
        d
    }
    #[test]
    fn disco() {
        let _com = crate::win::Com::sta();
        let d = Dir::new("disco");
        let secret = "texto-reservado-ação-123";
        let raw = {
            let mut s = Store::new(&d.0);
            assert!(s.load() && s.items.is_empty(), "sem arquivo começa vazio");
            s.add(text(secret), None);
            s.pin(s.items[0].id, true);
            s.add(text("#ABCDEF"), None);
            let mut it = Item { when: now(), ..Default::default() };
            let png = make_image(&dib_to_bmp(&dib()).unwrap(), false, &mut it).unwrap();
            assert!(it.w == 300 && it.h == 20 && !it.thumb.is_empty(), "imagem vira PNG com miniatura");
            let t = decode(&it.thumb, 0).unwrap();
            assert_eq!((t.1, t.2, &t.0.bgra[..4]), (96, 6, &[0x40, 0x40, 0x40, 255][..]));
            assert!(s.add(it.clone(), Some(&png)) && s.items[0].kind == Type::Image);
            assert!(s.add(it.clone(), Some(&png)) && s.items.len() == 3, "imagem repetida não duplica");
            assert_eq!(s.image(s.items[0].id).unwrap(), png);
            let raw = fs::read(s.image_path(s.items[0].id)).unwrap();
            assert!(!has(&raw, b"PNG") && !has(&raw, b"IHDR"), "imagem cifrada no disco");
            it.hash = 1;
            assert!(!s.add(it, Some(&vec![0; MAX_IMAGE + 1])) && s.items.len() == 3, "imagem acima do limite não entra");
            assert!(s.save());
            let raw = fs::read(s.list_path()).unwrap();
            assert!(!has(&raw, &secret.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()) && !has(&raw, b"texto-reservado"), "lista cifrada no disco");
            assert!(!d.0.join("lista.dat.tmp").exists(), "sem temporário para trás");
            raw
        };
        let mut s = Store::new(&d.0);
        assert!(s.load() && s.items.len() == 3 && shown(&s.items[2]) == secret && s.items[2].pin && s.items[2].app == "notepad", "abre como estava");
        let img = s.items[0].id;
        s.add(text("depois"), None);
        assert!(s.items[0].id > img, "número novo não repete");
        fs::write(d.0.join("999.img"), b"").unwrap();
        let mut t = Store::new(&d.0);
        t.load();
        assert!(!d.0.join("999.img").exists() && t.image_path(img).exists(), "imagem perdida é apagada; a da lista fica");
        let mut bad = raw; // arquivo mexido: não abre e não cai
        let mid = bad.len() / 2;
        bad[mid] ^= 0xFF;
        fs::write(s.list_path(), &bad).unwrap();
        let mut u = Store::new(&d.0);
        assert!(!u.load() && u.items.is_empty() && u.last == img, "arquivo estragado começa vazio, sem reusar o número das imagens");
        let mut fake = [MAGIC, 5, 1].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>(); // cifrado, mas com tamanho mentiroso por dentro
        fake.resize(64, 0xFF);
        sealed::write(&s.list_path(), &fake).unwrap();
        assert!(!u.load() && u.items.is_empty(), "tamanho mentiroso é recusado");
        s.clear();
        assert!(s.save() && !s.list_path().exists() && !s.image_path(img).exists(), "apagar tudo tira a lista e as imagens do disco");
        assert!(dib_to_bmp(b"abc").is_none() && make_image(&[7; 100], true, &mut Item::default()).is_none(), "DIB curto e PNG falso recusados");
    }
    /// Os bytes que o C++ grava (antes da cifra): quem já usa o Vizu não perde o histórico.
    #[test]
    fn formato_do_cpp() {
        let d = Dir::new("formato");
        fs::create_dir(&d.0).unwrap();
        let mut b: Vec<u8> = [MAGIC, 9, 1, 7, 1 | 0x100].iter().flat_map(|v| v.to_le_bytes()).collect();
        b.extend(133_000_000_000_000_000u64.to_le_bytes());
        b.extend(0u64.to_le_bytes());
        b.extend([0; 12]);
        for t in ["www.a.b", "chrome"] { b.extend((t.len() as u32 * 2).to_le_bytes()); b.extend(t.encode_utf16().flat_map(u16::to_le_bytes)); }
        b.extend(0u32.to_le_bytes());
        let mut s = Store::new(&d.0);
        sealed::write(&s.list_path(), &b).unwrap();
        assert!(s.load() && s.save());
        let i = &s.items[0];
        assert_eq!((i.id, i.kind, i.pin, i.when, shown(i).as_str(), i.app.as_str(), s.last), (7, Type::Link, true, 133_000_000_000_000_000, "www.a.b", "chrome", 9));
        assert_eq!(sealed::read(&s.list_path()).unwrap(), b);
    }
}

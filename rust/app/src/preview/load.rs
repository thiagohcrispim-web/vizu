//! Carregamento das prévias numa thread só, e o cache (Vizu.cpp 401-505).
use crate::{app, msg};
use std::{collections::{HashSet, VecDeque}, panic::{catch_unwind, AssertUnwindSafe}, path::{Path, PathBuf}, rc::Rc, sync::{Condvar, Mutex}};
use vizu_core::{convert, dib::Dib, formats::Info, win::Com};

/// `cx` 0 = automático (tamanho da tela, sem passar do nativo); 1 = só as informações.
struct Job { path: PathBuf, cx: u32, page: i32, info: bool, screen: u32 }
pub struct Loaded { pub path: PathBuf, pub cx: u32, pub page: i32, pub dib: Option<Dib>, pub alpha: bool, pub pages: i32, pub info: Option<Info> }

static QUEUE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static READY: Condvar = Condvar::new();
fn queue() -> std::sync::MutexGuard<'static, VecDeque<Job>> { QUEUE.lock().unwrap_or_else(|p| p.into_inner()) }

pub fn start() { std::thread::spawn(|| { let _com = Com::sta(); loop { work(); } }); }
fn work() {
    let j = loop {
        let mut q = queue();
        if let Some(j) = q.pop_front() { break j; }
        drop(READY.wait(q));
    };
    app::main_target().post_box(msg::LOADED, 0, load(j));
}
/// Arquivo ruim não derruba o programa: vira o ícone dele.
fn load(j: Job) -> Loaded {
    let safe = AssertUnwindSafe(&j);
    let info = j.info.then(|| catch_unwind(|| convert::file_info(&safe.path)).ok().and_then(Result::ok).unwrap_or_default());
    let cx = match (&info, j.cx) {
        (Some(i), 0) if i.w > 0 && i.h > 0 && i.note.is_empty() => j.screen.min(i.w.max(i.h)),
        (_, 0) => j.screen,
        (_, cx) => cx,
    };
    let mut l = Loaded { path: j.path.clone(), cx: j.cx, page: j.page, dib: None, alpha: true, pages: 1, info };
    if j.cx == 1 { return l; }
    let icon = || catch_unwind(|| convert::icon_image(&safe.path)).ok().and_then(Result::ok);
    match catch_unwind(|| convert::render_file(&safe.path, cx, safe.page as u32)) {
        Ok(Ok(r)) => (l.dib, l.alpha, l.pages) = (Some(r.dib), r.alpha, r.pages as i32),
        r => { if let Ok(Err(e)) = r { vizu_core::diag::log(&format!("prévia: {e}")); } l.dib = icon(); }
    }
    l
}

pub struct Entry { path: PathBuf, page: i32, pub cx: u32, pub dib: Rc<Dib>, pub alpha: bool, pub pages: i32, used: u64 }
#[derive(Default)]
pub struct Cache { pending: HashSet<(PathBuf, i32, u32)>, images: Vec<Entry>, infos: Vec<(PathBuf, Info)>, tick: u64 }
impl Cache {
    pub fn info(&self, p: &Path) -> Option<&Info> { self.infos.iter().find(|e| e.0 == p).map(|e| &e.1) }
    pub fn get(&mut self, p: &Path, page: i32) -> Option<&Entry> {
        self.tick += 1;
        let e = self.images.iter_mut().filter(|e| e.page == page && e.path == p).max_by_key(|e| e.cx)?;
        e.used = self.tick;
        Some(e)
    }
    pub fn request(&mut self, path: &Path, cx: u32, page: i32, info: bool, urgent: bool, screen: u32) {
        if !self.pending.insert((path.into(), page, cx)) { return; }
        let j = Job { path: path.into(), cx, page, info, screen };
        if urgent { queue().push_front(j); } else { queue().push_back(j); }
        READY.notify_one();
    }
    pub fn arrived(&mut self, l: &Loaded) {
        self.pending.remove(&(l.path.clone(), l.page, l.cx));
        let Some(i) = &l.info else { return };
        self.infos.retain(|e| e.0 != l.path);
        self.infos.push((l.path.clone(), i.clone()));
        if self.infos.len() > 32 { self.infos.remove(0); }
    }
    /// Guarda no máximo 6 imagens: sai a menos usada, nunca a exibida.
    pub fn put(&mut self, l: &Loaded, dib: Rc<Dib>, shown: Option<&Rc<Dib>>) {
        self.tick += 1;
        self.images.push(Entry { path: l.path.clone(), page: l.page, cx: l.cx, dib, alpha: l.alpha, pages: l.pages, used: self.tick });
        while self.images.len() > 6 {
            let Some(i) = self.images.iter().enumerate().filter(|(_, e)| !shown.is_some_and(|s| Rc::ptr_eq(s, &e.dib))).min_by_key(|(_, e)| e.used).map(|x| x.0) else { break };
            self.images.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn loaded(n: &str, cx: u32) -> Loaded { Loaded { path: n.into(), cx, page: 0, dib: None, alpha: false, pages: 1, info: Some(Info::default()) } }
    #[test]
    fn cache_poupa_a_exibida() {
        let mut c = Cache::default();
        let dib = || Rc::new(Dib::new(1, 1).unwrap());
        let shown = dib();
        c.put(&loaded("0", 0), shown.clone(), None);
        for i in 1..9 { c.put(&loaded(&i.to_string(), 0), dib(), Some(&shown)); }
        assert_eq!(c.images.len(), 6);
        assert!(c.get(Path::new("0"), 0).is_some() && c.get(Path::new("3"), 0).is_none() && c.get(Path::new("4"), 0).is_some());
        assert!(c.get(Path::new("0"), 1).is_none());
        c.put(&loaded("0", 900), dib(), Some(&shown));
        assert_eq!(c.get(Path::new("0"), 0).unwrap().cx, 900); // a maior versão
        for i in 0..40 { c.arrived(&loaded(&i.to_string(), 0)); c.arrived(&loaded("x", 0)); }
        assert_eq!((c.infos.len(), c.info(Path::new("x")).is_some(), c.info(Path::new("0")).is_some()), (32, true, false));
    }
}

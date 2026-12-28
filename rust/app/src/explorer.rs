//! Fonte: Vizu.cpp 209-399 (lista em foco, seleção e ordem da seleção no Explorer e na Área de Trabalho). Dono: D.
use crate::{hotkeys, win::{class_of, visible}};
use std::{cell::RefCell, path::PathBuf};
use vizu_core::{error::{Error, Res}, text::{is_file, path_from_wide}};
use windows::{core::Interface, Win32::{Foundation::HWND, System::{Com::*, Variant::VARIANT}, UI::{Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU}, Shell::*, WindowsAndMessaging::*}}};

thread_local! {
    /// O que view_for() achou, para o diagnóstico.
    static PROBE: RefCell<String> = const { RefCell::new(String::new()) };
    /// Ordem dos cliques. O Explorer não guarda essa ordem: a cada mudança, itens novos entram no fim e os desmarcados saem.
    static ORDER: RefCell<(isize, Vec<PathBuf>)> = const { RefCell::new((0, vec![])) };
}
pub fn probe() -> String { PROBE.with_borrow(Clone::clone) }

/// A janela da frente e o que o Windows sabe do foco nela.
pub fn gui_info() -> Option<(HWND, GUITHREADINFO)> {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() { return None; }
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(fg, None), &mut g) }.ok()?;
    Some((fg, g))
}
pub fn parent_of(h: HWND) -> Option<HWND> { unsafe { GetParent(h) }.ok().filter(|p| !p.is_invalid()) }

/// Lista de arquivos (SHELLDLL_DefView) com o foco, sem renomear nem menu aberto (FocusedFileList). Roda a cada 300 ms: só lê janelas.
pub fn focused_list() -> Option<HWND> {
    let (fg, g) = gui_info()?;
    // Na área de trabalho, segurar Alt põe a janela do desktop em "modo menu" (o Windows espera um atalho de menu
    // que ela nem tem); no Explorer isso não acontece. Por isso o modo menu só barra fora da área de trabalho.
    let desk = matches!(class_of(fg).as_str(), "Progman" | "WorkerW");
    if g.flags.0 & (GUI_POPUPMENUMODE.0 | GUI_INMOVESIZE.0) != 0 { return None; }
    if g.flags.0 & GUI_INMENUMODE.0 != 0 && !(desk && unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } < 0) { return None; }
    let f = g.hwndFocus;
    // Explorer: DirectUIHWND. Área de trabalho: SysListView32, também filho do SHELLDLL_DefView.
    if f.is_invalid() || !matches!(class_of(f).as_str(), "DirectUIHWND" | "SysListView32") { return None; }
    // Cursor de texto em outra janela = renomeando ou digitando. Na própria lista ele aparece com
    // acessibilidade (Lupa, Narrador, indicador do cursor) e alguns teclados/IMEs: não é digitação.
    if !g.hwndCaret.is_invalid() && g.hwndCaret != f { return None; }
    parent_of(f).filter(|p| class_of(*p) == "SHELLDLL_DefView")
}

fn active_view(d: &IDispatch) -> Option<(IShellView, HWND)> {
    unsafe {
        let b: IShellBrowser = d.cast::<IServiceProvider>().ok()?.QueryService(&SID_STopLevelBrowser).ok()?;
        let v = b.QueryActiveShellView().ok()?;
        let h = v.GetWindow().unwrap_or_default();
        Some((v, h))
    }
}
/// A vista do Explorer dona da lista. 1º: a vista ativa cuja janela é exatamente `list`. 2º (Explorer novo, com partes
/// em WinUI, em que o identificador não bate): a vista ativa da mesma janela principal, visível. 3º: a área de trabalho.
fn view_for(list: HWND) -> Option<IShellView> {
    let say = |s: String| PROBE.set(s);
    let sw: IShellWindows = match unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) } {
        Ok(s) => s,
        Err(e) => { say(format!("ShellWindows falhou (0x{:08X})", e.code().0 as u32)); return None; }
    };
    let n = unsafe { sw.Count() }.unwrap_or(0);
    let windows = || (0..n).filter_map(|i| unsafe { sw.Item(&VARIANT::from(i)) }.ok());
    let exact = |d: IDispatch| active_view(&d).filter(|(_, h)| *h == list).map(|v| v.0);
    let same_window = || {
        let root = unsafe { GetAncestor(list, GA_ROOT) };
        windows().filter(|d| d.cast::<IWebBrowser2>().ok().and_then(|w| unsafe { w.HWND() }.ok()).is_some_and(|h| h.0 == root.0 as isize))
            .find_map(|d| active_view(&d).filter(|(_, h)| !h.is_invalid() && visible(*h)).map(|v| v.0))
    };
    let desktop = || { let mut h = 0; unsafe { sw.FindWindowSW(&VARIANT::default(), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH) }.ok().and_then(exact) };
    let found = windows().find_map(exact).map(|v| (v, "exata")).or_else(|| same_window().map(|v| (v, "pela janela principal"))).or_else(|| desktop().map(|v| (v, "área de trabalho")));
    say(format!("janelas do Explorer: {n} · vista da lista: {}", found.as_ref().map_or("NÃO encontrada", |f| f.1)));
    found.map(|f| f.0)
}
fn path_of(i: &IShellItem) -> Option<PathBuf> {
    unsafe {
        let p = i.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        if p.is_null() { return None; }
        let r = path_from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0 as _));
        Some(r)
    }
}
fn items(a: &IShellItemArray) -> impl Iterator<Item = IShellItem> + '_ { (0..unsafe { a.GetCount() }.unwrap_or(0)).filter_map(|i| unsafe { a.GetItemAt(i) }.ok()) }

/// O arquivo com foco e os vizinhos, para as setas da prévia (FocusedFile).
pub fn focused_file(list: HWND) -> Res<(PathBuf, Vec<PathBuf>)> {
    let none = || Error::msg("nenhum arquivo em foco");
    unsafe {
        let v: IFolderView2 = view_for(list).ok_or_else(none)?.cast()?;
        let mut at = v.GetSelectedItem(-1)?;
        if at < 0 { return Err(none()); }
        // com vários selecionados, o item com foco é o que acabou de ser escolhido
        if let Ok(f) = v.GetFocusedItem() {
            if f >= 0 {
                if let (Ok(sel), Ok(item)) = (v.GetSelection(false), v.GetItem::<IShellItem>(f)) {
                    if items(&sel).any(|s| s.Compare(&item, SICHINT_CANONICAL.0 as u32).is_ok_and(|o| o == 0)) { at = f; }
                }
            }
        }
        let path = path_of(&v.GetItem::<IShellItem>(at)?).ok_or_else(none)?;
        let count = v.ItemCount(SVGIO_ALLVIEW).unwrap_or(0);
        let near = [at + 1, at - 1, at + 2].into_iter().filter(|j| (0..count).contains(j)).filter_map(|j| path_of(&v.GetItem::<IShellItem>(j).ok()?)).filter(|p| is_file(p)).collect();
        Ok((path, near))
    }
}
/// Solta a seleção da lista (inspeção).
pub fn deselect(list: HWND) -> Res<()> { unsafe { view_for(list).ok_or_else(|| Error::msg("lista não encontrada"))?.SelectItem(std::ptr::null(), SVSI_DESELECTOTHERS.0 as u32)?; } Ok(()) }
/// Na ordem padrão do Explorer (sem SVGIO_FLAG_VIEWORDER).
pub fn selected(list: HWND) -> Res<Vec<PathBuf>> {
    let arr: Option<IShellItemArray> = view_for(list).and_then(|v| unsafe { v.GetItemObject(SVGIO_SELECTION) }.ok());
    let files: Vec<PathBuf> = arr.iter().flat_map(|a| items(a)).filter_map(|i| path_of(&i)).filter(|p| is_file(p)).collect();
    hotkeys::log(&format!("seleção: {} arquivo(s) · {}", files.len(), probe())); // para o diagnóstico
    Ok(files)
}
/// Atualiza e devolve a seleção na ordem em que a pessoa clicou (SyncSelectionOrder e g_selOrder).
pub fn selected_in_order(list: HWND) -> Res<Vec<PathBuf>> {
    let now = selected(list)?;
    ORDER.with_borrow_mut(|(view, order)| {
        if std::mem::replace(view, list.0 as isize) != list.0 as isize { order.clear(); }
        merge(order, now);
        Ok(order.clone())
    })
}
/// Quem saiu da seleção sai; os novos entram no fim (Shift+clique e Ctrl+A, na ordem da pasta).
fn merge(order: &mut Vec<PathBuf>, now: Vec<PathBuf>) {
    let set: std::collections::HashSet<&PathBuf> = now.iter().collect();
    order.retain(|f| set.contains(f));
    let had: std::collections::HashSet<PathBuf> = order.iter().cloned().collect();
    order.extend(now.into_iter().filter(|f| !had.contains(f)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordem_dos_cliques() {
        let v = |s: &str| s.chars().map(|c| PathBuf::from(c.to_string())).collect::<Vec<_>>();
        let mut o = v("ca");
        merge(&mut o, v("abc")); // o Explorer devolve na ordem da pasta
        assert_eq!(o, v("cab"));
        merge(&mut o, v("bcd"));
        assert_eq!(o, v("cbd"));
        merge(&mut o, vec![]);
        assert!(o.is_empty());
    }
    /// Sem Explorer aberto, tudo volta vazio ou com erro, sem travar.
    #[test]
    fn sem_explorer() {
        let _com = vizu_core::win::Com::sta();
        let h = unsafe { GetDesktopWindow() };
        assert!(focused_file(h).is_err() && selected_in_order(h).unwrap().is_empty());
        assert!(!probe().is_empty());
    }
}

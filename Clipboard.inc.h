// Clipboard.inc.h - histórico da área de transferência: quem escuta (AddClipboardFormatListener) e a janela com a lista.
// Incluído no Vizu.cpp depois do CleanUi.inc.h. As regras do que pode ser guardado, os limites e a cifra ficam no ClipStore.h.
// Desligado por padrão, fora da edição Lite. Nada do que passa por aqui vai para o log, os relatórios ou a internet.

struct ClipEngine {
    HWND wnd = nullptr;              // janela invisível que recebe WM_CLIPBOARDUPDATE
    bool loaded = false, dirty = false;
    clip::Store store;
    DWORD own = 0;                   // número da cópia que o próprio histórico fez
    DWORD gen = 0;                   // muda ao desligar ou apagar tudo: imagem ainda em preparo é descartada
    int tries = 0;                   // a área de transferência estava ocupada
};
static ClipEngine g_clip;
struct ClipShot { clip::Item it; std::vector<BYTE> raw, png; bool isPng = false; DWORD gen = 0; };
enum : UINT { WM_CLIP_IMAGE = WM_APP + 1 };
enum : UINT_PTR { kClipRetry = 1, kClipSave = 2 };

static bool ClipOn() { return !g_lite && ReadDword(L"ClipOn", 0) != 0; }
static void ClipRepaint();
static clip::Store& ClipList() {
    if (!g_clip.loaded) { g_clip.loaded = true; g_clip.store = clip::Store(DataPath(L"area-de-transferencia")); g_clip.store.Load(); }
    return g_clip.store;
}
static void ClipSaveNow() {
    if (!g_clip.loaded || !g_clip.dirty) return;
    if (g_clip.store.Save()) g_clip.dirty = false;
    if (g_clip.wnd) KillTimer(g_clip.wnd, kClipSave);
}
static void ClipChanged(bool now) { // apagar e fixar gravam na hora; uma cópia nova espera 1 s (várias seguidas viram uma gravação)
    g_clip.dirty = true;
    if (now || !g_clip.wnd) ClipSaveNow(); else SetTimer(g_clip.wnd, kClipSave, 1000, nullptr);
    ClipRepaint();
}

static std::wstring ClipExeOf(HWND w) { // caminho do programa dono da janela; vazio = não deu para saber
    DWORD pid = 0;
    if (!w || !GetWindowThreadProcessId(w, &pid) || !pid) return L"";
    wchar_t path[MAX_PATH * 2] = {}; DWORD n = MAX_PATH * 2;
    if (HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)) {
        if (!QueryFullProcessImageNameW(p, 0, path, &n)) path[0] = 0;
        CloseHandle(p);
    }
    return path;
}
static bool ClipBytes(UINT format, std::vector<BYTE>& out, size_t limit) { // com a área de transferência aberta
    HANDLE h = GetClipboardData(format);
    const size_t n = h ? GlobalSize(h) : 0;
    if (!n || n > limit) return false;
    const BYTE* p = (const BYTE*)GlobalLock(h);
    if (!p) return false;
    out.assign(p, p + n); GlobalUnlock(h);
    return true;
}

static void ClipRead() { // algo foi copiado
    static const UINT fExclude = RegisterClipboardFormatW(L"ExcludeClipboardContentFromMonitorProcessing"), fHistory = RegisterClipboardFormatW(L"CanIncludeInClipboardHistory"),
                      fViewer = RegisterClipboardFormatW(L"Clipboard Viewer Ignore"), fPng = RegisterClipboardFormatW(L"PNG");
    if (!ClipOn() || GetClipboardSequenceNumber() == g_clip.own) { g_clip.tries = 0; return; }
    // O dono é lido ANTES de abrir: com a área de transferência aberta por nós ele pode vir vazio.
    const DWORD seq = GetClipboardSequenceNumber();
    const HWND owner = GetClipboardOwner();
    const std::wstring from = ClipExeOf(owner), front = ClipExeOf(GetForegroundWindow()), extra = ReadStr(L"ClipIgnore", L"");
    bool open = OpenClipboard(g_clip.wnd) != FALSE;
    if (open && GetClipboardSequenceNumber() != seq) { CloseClipboard(); open = false; } // mudou no meio: o dono lido não vale mais
    if (!open) { // outro programa ainda está usando: tenta de novo por até 1 s
        if (++g_clip.tries <= 10) SetTimer(g_clip.wnd, kClipRetry, 100, nullptr); else g_clip.tries = 0;
        return;
    }
    g_clip.tries = 0;
    // Regras de privacidade antes de ler qualquer conteúdo.
    clip::Marks m;
    m.exclude = IsClipboardFormatAvailable(fExclude) != FALSE;
    m.viewerIgnore = IsClipboardFormatAvailable(fViewer) != FALSE;
    m.hasHistory = IsClipboardFormatAvailable(fHistory) != FALSE;
    std::vector<BYTE> b;
    if (m.hasHistory && ClipBytes(fHistory, b, 4096) && b.size() >= sizeof(DWORD)) memcpy(&m.history, b.data(), sizeof(DWORD)); // ilegível = 0 = não guardar
    const bool ok = clip::MayStore(m) && clip::SourceOk(owner != nullptr, from, front, extra);
    ClipShot shot; bool got = false;
    if (ok) {
        clip::Item& it = shot.it;
        it.when = clip::Now(); it.app = clip::Stem(owner ? from : front);
        if (HDROP d = (HDROP)(IsClipboardFormatAvailable(CF_HDROP) ? GetClipboardData(CF_HDROP) : nullptr)) {
            const UINT n = DragQueryFileW(d, 0xFFFFFFFF, nullptr, 0);
            for (UINT i = 0; i < n; ++i) {
                std::wstring f(DragQueryFileW(d, i, nullptr, 0), L'\0');
                DragQueryFileW(d, i, &f[0], (UINT)f.size() + 1);
                it.text += (i ? L"\n" : L"") + f;
            }
            it.type = clip::kFiles; got = !it.text.empty();
        } else if (IsClipboardFormatAvailable(CF_UNICODETEXT) && ClipBytes(CF_UNICODETEXT, b, (clip::kMaxText + 1) * 2 + 4096)) {
            it.text.assign((const wchar_t*)b.data(), b.size() / 2);
            it.text.resize(wcsnlen(it.text.c_str(), it.text.size()));
            it.type = clip::TypeOf(it.text); got = !clip::Trim(it.text).empty();
            if (clip::SecretLink(it.text)) { SecureZeroMemory(&it.text[0], it.text.size() * 2); it.text.clear(); CloseClipboard(); SecureZeroMemory(b.data(), b.size()); return; }
        }
        if (!got && (shot.isPng = IsClipboardFormatAvailable(fPng) && ClipBytes(fPng, shot.raw, clip::kMaxImage))) it.type = clip::kImage;
        else if (!got && IsClipboardFormatAvailable(CF_DIB) && ClipBytes(CF_DIB, shot.raw, clip::kMaxRaw)) it.type = clip::kImage;
    }
    CloseClipboard();
    if (!b.empty()) SecureZeroMemory(b.data(), b.size());
    if (got) { if (ClipList().Add(shot.it)) ClipChanged(false); return; }
    if (shot.raw.empty()) return;
    // Imagem: o PNG e a miniatura são feitos fora da tela; quem guarda é sempre a thread principal.
    shot.it.text.clear(); shot.gen = g_clip.gen;
    std::thread([s = new ClipShot(std::move(shot)), to = g_clip.wnd] {
        const HRESULT co = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        if (!s->isPng) s->raw = clip::DibToBmp(s->raw.data(), s->raw.size());
        const bool made = clip::MakeImage(s->raw, s->isPng, s->it, s->png);
        s->raw = {};
        if (SUCCEEDED(co)) CoUninitialize();
        if (!made || !PostMessageW(to, WM_CLIP_IMAGE, 0, (LPARAM)s)) delete s;
    }).detach();
}

static LRESULT CALLBACK ClipListenProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_CLIPBOARDUPDATE: g_clip.tries = 0; ClipRead(); return 0;
    case WM_TIMER: KillTimer(h, wp); if (wp == kClipRetry) ClipRead(); else if (wp == kClipSave) ClipSaveNow(); return 0;
    case WM_CLIP_IMAGE: {
        std::unique_ptr<ClipShot> s((ClipShot*)lp);
        if (s->gen == g_clip.gen && ClipOn() && ClipList().Add(s->it, &s->png)) ClipChanged(false);
        return 0;
    }
    }
    return DefWindowProcW(h, msg, wp, lp);
}
static void ClipSync() { // liga ou desliga a escuta conforme o ajuste
    const bool on = ClipOn();
    if (on && !g_clip.wnd) {
        static bool reg = false;
        if (!reg) { WNDCLASSW wc = {}; wc.lpfnWndProc = ClipListenProc; wc.hInstance = g_inst; wc.lpszClassName = L"VizuClipListen"; RegisterClassW(&wc); reg = true; }
        g_clip.wnd = CreateWindowExW(0, L"VizuClipListen", nullptr, 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, g_inst, nullptr);
        if (g_clip.wnd && !AddClipboardFormatListener(g_clip.wnd)) { DestroyWindow(g_clip.wnd); g_clip.wnd = nullptr; }
    } else if (!on && g_clip.wnd) {
        ClipSaveNow(); ++g_clip.gen;
        RemoveClipboardFormatListener(g_clip.wnd); DestroyWindow(g_clip.wnd); g_clip.wnd = nullptr;
    }
}
static void ClipShutdown() { ClipSaveNow(); if (g_clip.wnd) { RemoveClipboardFormatListener(g_clip.wnd); DestroyWindow(g_clip.wnd); g_clip.wnd = nullptr; } }

// ---------- copiar de novo ----------

static HGLOBAL ClipMem(const void* p, size_t n) {
    HGLOBAL m = GlobalAlloc(GMEM_MOVEABLE, n);
    if (m) { memcpy(GlobalLock(m), p, n); GlobalUnlock(m); }
    return m;
}
static bool ClipCopy(DWORD id, std::wstring& why) {
    clip::Item* it = ClipList().Find(id);
    if (!it) return false;
    std::vector<std::pair<UINT, HGLOBAL>> data;
    if (it->type == clip::kImage) {
        std::vector<BYTE> png; clip::Pixels px;
        if (!g_clip.store.Image(id, png) || !clip::Decode(png, 0, px)) { why = T(L"Não foi possível abrir esta imagem.", L"Couldn't open this image.", L"No se pudo abrir esta imagen."); return false; }
        const size_t row = ((size_t)px.w * 3 + 3) & ~(size_t)3;
        std::vector<BYTE> dib(sizeof(BITMAPINFOHEADER) + row * px.h);
        BITMAPINFOHEADER b = {}; b.biSize = sizeof(b); b.biWidth = (LONG)px.w; b.biHeight = (LONG)px.h; b.biPlanes = 1; b.biBitCount = 24;
        memcpy(dib.data(), &b, sizeof(b));
        for (UINT y = 0; y < px.h; ++y) { // sobre branco, de baixo para cima
            const BYTE* s = &px.bgra[(size_t)(px.h - 1 - y) * px.w * 4]; BYTE* d = &dib[sizeof(b) + y * row];
            for (UINT x = 0; x < px.w; ++x, s += 4, d += 3) for (int c = 0; c < 3; ++c) d[c] = (BYTE)(s[c] + (255 - s[3]));
        }
        data.push_back({RegisterClipboardFormatW(L"PNG"), ClipMem(png.data(), png.size())});
        data.push_back({CF_DIB, ClipMem(dib.data(), dib.size())});
    } else if (it->type == clip::kFiles) {
        std::wstring list, line;
        for (size_t i = 0; i <= it->text.size(); ++i) {
            if (i < it->text.size() && it->text[i] != L'\n') { line += it->text[i]; continue; }
            if (GetFileAttributesW(line.c_str()) != INVALID_FILE_ATTRIBUTES) { list += line; list += L'\0'; }
            line.clear();
        }
        if (list.empty()) { why = T(L"O arquivo não está mais nesse lugar.", L"The file is no longer there.", L"El archivo ya no está en ese lugar."); return false; }
        list += L'\0';
        std::vector<BYTE> b(sizeof(DROPFILES) + list.size() * sizeof(wchar_t));
        DROPFILES df = {}; df.pFiles = sizeof(df); df.fWide = TRUE;
        memcpy(b.data(), &df, sizeof(df)); memcpy(b.data() + sizeof(df), list.data(), list.size() * sizeof(wchar_t));
        const DWORD copy = DROPEFFECT_COPY; // sempre cópia: colar nunca move o original
        data.push_back({CF_HDROP, ClipMem(b.data(), b.size())});
        data.push_back({RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT), ClipMem(&copy, sizeof(copy))});
    } else data.push_back({CF_UNICODETEXT, ClipMem(it->text.c_str(), (it->text.size() + 1) * sizeof(wchar_t))});
    bool ok = false;
    if (OpenClipboard(g_wnd)) {
        EmptyClipboard();
        for (auto& d : data) if (d.second && SetClipboardData(d.first, d.second)) { d.second = nullptr; ok = true; }
        CloseClipboard();
        g_clip.own = GetClipboardSequenceNumber();
    }
    for (auto& d : data) if (d.second) GlobalFree(d.second);
    if (!ok) { why = T(L"Outro programa está usando a área de transferência. Tente de novo.", L"Another program is using the clipboard. Try again.", L"Otro programa está usando el portapapeles. Inténtalo de nuevo."); return false; }
    for (size_t i = 1; i < g_clip.store.items.size(); ++i) if (g_clip.store.items[i].id == id) { // volta para o topo
        std::rotate(g_clip.store.items.begin(), g_clip.store.items.begin() + (ptrdiff_t)i, g_clip.store.items.begin() + (ptrdiff_t)i + 1); break;
    }
    g_clip.store.items[0].when = clip::Now();
    ClipChanged(false);
    return true;
}

// ---------- janela ----------

struct ClipUi {
    HWND wnd = nullptr;
    ui::Surface surf;
    std::vector<std::pair<int, D2D1_RECT_F>> hits;
    std::vector<DWORD> shown;                    // ids na ordem da tela
    std::map<DWORD, ID2D1Bitmap*> thumbs;
    std::wstring query, msg;
    int hot = 0, type = -1, sel = 0;             // sel: linha escolhida pelo teclado
    DWORD follow = 0;                            // depois de fixar, a escolha acompanha o item
    float scroll = 0, page = 0, max = 0;
    bool ask = false, reveal = false, closing = false, down = false; // ask: confirmando "Apagar tudo"
    POINT mouse = {-100000, -100000};
};
static ClipUi g_cb;
enum { kCbClose = 1, kCbSearch, kCbClear, kCbClearYes, kCbClearNo, kCbTurnOn, kCbType0 = 10, kCbRow0 = 1000, kCbPin0 = 2000, kCbDel0 = 3000 };
static const float kCbRowH = 58;

static void ClipRepaint() { if (g_cb.wnd) InvalidateRect(g_cb.wnd, nullptr, FALSE); }
static void ClipDropThumbs() { for (auto& t : g_cb.thumbs) if (t.second) t.second->Release(); g_cb.thumbs.clear(); }
static std::wstring ClipWhen(ULONGLONG t) {
    const ULONGLONG now = clip::Now(), min = now > t ? (now - t) / 600000000ull : 0;
    wchar_t b[48];
    if (min < 1) return T(L"agora", L"now", L"ahora");
    if (min < 60) { swprintf(b, 48, T(L"há %d min", L"%d min ago", L"hace %d min"), (int)min); return b; }
    if (min < 24 * 60) { swprintf(b, 48, T(L"há %d h", L"%d h ago", L"hace %d h"), (int)(min / 60)); return b; }
    FILETIME f = {(DWORD)t, (DWORD)(t >> 32)}, l; SYSTEMTIME s; FileTimeToLocalFileTime(&f, &l); FileTimeToSystemTime(&l, &s);
    swprintf(b, 48, L"%02d/%02d %02d:%02d", s.wDay, s.wMonth, s.wHour, s.wMinute);
    return b;
}
static std::wstring ClipTitle(const clip::Item& it) { // uma linha
    if (it.type == clip::kImage) return std::wstring(T(L"Imagem", L"Image", L"Imagen")) + L" " + std::to_wstring(it.w) + L" × " + std::to_wstring(it.h);
    if (it.type == clip::kFiles) {
        const std::wstring first = it.text.substr(0, it.text.find(L'\n'));
        const size_t n = (size_t)std::count(it.text.begin(), it.text.end(), L'\n');
        return first.substr(first.find_last_of(L'\\') + 1) + (n ? L"  +" + std::to_wstring(n) : L"");
    }
    std::wstring out;
    for (wchar_t c : clip::Trim(it.text.substr(0, 2000))) {
        if (c < 32 || c == L' ') { if (!out.empty() && out.back() != L' ') out += L' '; } else out += c;
        if (out.size() >= 200) break;
    }
    return out;
}
static const char* const kClipIcon[clip::kTypes] = {
    "M4 7V4h16v3M9 20h6M12 4v16", "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71", "",
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2M21 15l-5-5L5 21", "M13 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9zM13 2v7h7"};
static const char* const kClipPin = "M12 17v5M9 10.76V4h6v6.76l3 3.24v3H6v-3z";
static const char* const kClipTrash = "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2";

static void CloseClipWindow() {
    if (!g_cb.wnd || g_cb.closing) return;
    if (!IsWindowVisible(g_cb.wnd) || IsIconic(g_cb.wnd)) { DestroyWindow(g_cb.wnd); return; }
    g_cb.closing = true; ClipRepaint();
}

static void PaintClip(HWND h) {
    g_cb.surf.hwnd = h;
    if (!g_cb.surf.Begin(g_d2d)) return;
    ID2D1RenderTarget* rt = g_cb.surf.rt;
    const ui::Theme& th = g_theme;
    ui::Tokens tk = ui::MakeTokens(th); ui::g_tokens = tk;
    const float s = WndScale(h);
    const D2D1_SIZE_F sz = rt->GetSize();
    const float W = sz.width, H = sz.height, x = 24 * s, R = W - 24 * s;
    rt->Clear(th.tint);
    ui::Backdrop(rt, th, W, H);
    ui::Painter p(rt, g_dw, th, tk, s);
    static ui::Anim an; static HWND last; an.Frame(); p.an = &an;
    if (last != h) { last = h; an.m.clear(); an.Start(1, 0, 1, 220); }
    p.mx = (float)g_cb.mouse.x; p.my = (float)g_cb.mouse.y; p.down = g_cb.down;
    const float openK = an.Get(1, g_cb.closing ? 0.0f : 1.0f, g_cb.closing ? 150.0f : 220.0f, g_cb.closing);
    if (g_cb.closing && openK <= 0.001f) { g_cb.surf.End(); PostMessageW(h, WM_CLOSE, 1, 0); return; }
    const float sc = an.reduced ? 1.0f : 0.98f + 0.02f * openK;
    rt->SetTransform(D2D1::Matrix3x2F::Scale(sc, sc, D2D1::Point2F(W / 2, H / 2)));
    const bool layer = openK < 0.999f;
    if (layer) rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), nullptr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1::IdentityMatrix(), openK), nullptr);
    const D2D1_COLOR_F acc = AccentOf(th), onAcc = OnAccentOf(th), danger = ui::Rgba(0xFF453A);
    const D2D1_COLOR_F field = th.dark ? ui::Rgba(0xFFFFFF, 0.06f) : ui::Rgba(0x000000, 0.045f), hov = th.dark ? ui::Rgba(0xFFFFFF, 0.08f) : ui::Rgba(0x000000, 0.05f);
    g_cb.hits.clear();
    auto hit = [&](int id, D2D1_RECT_F r) { g_cb.hits.push_back({id, r}); return g_cb.hot == id; };
    clip::Store& st = ClipList();

    // topo: título, apagar tudo e fechar
    float y = 20 * s;
    p.Text(T(L"Área de transferência", L"Clipboard", L"Portapapeles"), D2D1::RectF(x, y, R - 170 * s, y + 34 * s), tk.t_title.size, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    D2D1_RECT_F r = D2D1::RectF(R - 34 * s, y, R, y + 34 * s);
    if (hit(kCbClose, r)) p.Fill(r, 10 * s, hov);
    p.FeatherIcon("x", r, 16, th.text2);
    if (!st.items.empty() && !g_cb.ask) {
        r = D2D1::RectF(R - 152 * s, y, R - 44 * s, y + 34 * s);
        p.Pill(r, T(L"Apagar tudo", L"Delete all", L"Borrar todo"), hit(kCbClear, r), false, kCbClear);
    }
    y += 48 * s;
    if (g_cb.ask) { // confirmação no lugar da busca e dos filtros
        const std::wstring q = std::wstring(T(L"Apagar os ", L"Delete all ", L"¿Borrar los ")) + std::to_wstring(st.items.size()) +
                               T(L" itens, inclusive os fixados? Não dá para desfazer.", L" items, including pinned ones? This can't be undone.", L" elementos, incluidos los fijados? No se puede deshacer.");
        p.Fill(D2D1::RectF(x, y, R, y + 84 * s), 12 * s, field);
        p.Text(q, D2D1::RectF(x + 14 * s, y + 6 * s, R - 14 * s, y + 40 * s), 13, th.text);
        r = D2D1::RectF(R - 248 * s, y + 42 * s, R - 132 * s, y + 74 * s); p.Pill(r, T(L"Cancelar", L"Cancel", L"Cancelar"), hit(kCbClearNo, r), false, kCbClearNo);
        r = D2D1::RectF(R - 124 * s, y + 42 * s, R - 12 * s, y + 74 * s); p.Pill(r, T(L"Apagar tudo", L"Delete all", L"Borrar todo"), hit(kCbClearYes, r), true, kCbClearYes);
    } else {
        r = D2D1::RectF(x, y, R, y + 38 * s);
        hit(kCbSearch, r);
        p.Fill(r, 10 * s, field); p.Stroke(r, 10 * s, acc, 1.2f * s);
        p.Feather("M19 11a8 8 0 1 1-16 0a8 8 0 1 1 16 0M21 21l-4.35-4.35", D2D1::RectF(x + 10 * s, y, x + 32 * s, y + 38 * s), 15, th.text2);
        const D2D1_RECT_F tr = D2D1::RectF(x + 40 * s, y, R - 12 * s, y + 38 * s);
        if (g_cb.query.empty()) p.Text(T(L"Buscar no histórico", L"Search the history", L"Buscar en el historial"), D2D1::RectF(tr.left + 3 * s, tr.top, tr.right, tr.bottom), 13.5f, th.text2);
        else p.Text(g_cb.query, tr, 13.5f, th.text);
        if ((GetTickCount() / 530) % 2 == 0) { const float cx = min(tr.right, tr.left + (g_cb.query.empty() ? 0 : p.Measure(g_cb.query, 13.5f)) + 1 * s); p.Fill(D2D1::RectF(cx, y + 10 * s, cx + 1.4f * s, y + 28 * s), 0, acc); }
        const std::wstring names[7] = {T(L"Tudo", L"All", L"Todo"), T(L"Texto", L"Text", L"Texto"), T(L"Links", L"Links", L"Enlaces"), T(L"Cores", L"Colors", L"Colores"), T(L"Imagens", L"Images", L"Imágenes"), T(L"Arquivos", L"Files", L"Archivos"), L""};
        float cx = x;
        for (int i = 0; i < 6; ++i) {
            const float w = p.Measure(names[i], 12.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 24 * s;
            r = D2D1::RectF(cx, y + 50 * s, cx + w, y + 80 * s);
            const bool on = g_cb.type == i - 1, hh = hit(kCbType0 + i, r);
            p.Fill(r, 10 * s, on ? acc : hh ? hov : field);
            p.Text(names[i], r, 12.5f, on ? onAcc : th.text2, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
            cx += w + 6 * s;
        }
    }
    y += 94 * s;

    // lista
    const float foot = 40 * s, top = y, bottom = H - foot, rh = kCbRowH * s;
    const std::vector<size_t> view = st.View(g_cb.type, g_cb.query);
    g_cb.shown.clear(); for (size_t i : view) g_cb.shown.push_back(st.items[i].id);
    const int n = (int)view.size();
    if (g_cb.follow) { for (int i = 0; i < n; ++i) if (g_cb.shown[(size_t)i] == g_cb.follow) { g_cb.sel = i; g_cb.reveal = true; } g_cb.follow = 0; }
    g_cb.sel = max(0, min(g_cb.sel, n - 1));
    g_cb.page = bottom - top; g_cb.max = max(0.0f, n * rh - g_cb.page);
    if (g_cb.reveal) { g_cb.reveal = false; g_cb.scroll = min(g_cb.scroll, g_cb.sel * rh); g_cb.scroll = max(g_cb.scroll, (g_cb.sel + 1) * rh - g_cb.page); }
    g_cb.scroll = max(0.0f, min(g_cb.scroll, g_cb.max));
    rt->PushAxisAlignedClip(D2D1::RectF(0, top, W, bottom), D2D1_ANTIALIAS_MODE_ALIASED);
    for (int i = max(0, (int)(g_cb.scroll / rh)); i < n; ++i) {
        const float ry = top + i * rh - g_cb.scroll;
        if (ry >= bottom) break;
        const clip::Item& it = st.items[view[(size_t)i]];
        const D2D1_RECT_F row = D2D1::RectF(x - 8 * s, ry + 2 * s, R + 8 * s, ry + rh - 2 * s), vis = D2D1::RectF(row.left, max(row.top, top), row.right, min(row.bottom, bottom));
        const float cy = (row.top + row.bottom) / 2;
        const bool over = p.Over(vis);
        const D2D1_RECT_F del = D2D1::RectF(row.right - 40 * s, cy - 15 * s, row.right - 10 * s, cy + 15 * s), pin = D2D1::RectF(del.left - 32 * s, del.top, del.left - 2 * s, del.bottom);
        hit(kCbRow0 + i, vis);
        if (i == g_cb.sel) p.Fill(row, 12 * s, th.dark ? ui::Rgba(0xFFFFFF, 0.10f) : ui::Rgba(0x000000, 0.07f)); else if (over) p.Fill(row, 12 * s, hov);
        const D2D1_RECT_F box = D2D1::RectF(row.left + 8 * s, cy - 19 * s, row.left + 46 * s, cy + 19 * s);
        UINT rgb = 0;
        if (it.type == clip::kColor && clip::HexColor(clip::Trim(it.text), &rgb)) { p.Fill(box, 9 * s, ui::Rgba(rgb)); p.Stroke(box, 9 * s, th.dark ? ui::Rgba(0xFFFFFF, 0.18f) : ui::Rgba(0x000000, 0.14f), 1 * s); }
        else {
            p.Fill(box, 9 * s, field);
            ID2D1Bitmap* bmp = nullptr;
            if (it.type == clip::kImage) {
                auto f = g_cb.thumbs.find(it.id);
                if (f == g_cb.thumbs.end()) {
                    clip::Pixels px;
                    if (clip::Decode(it.thumb, 0, px)) rt->CreateBitmap(D2D1::SizeU(px.w, px.h), px.bgra.data(), px.w * 4, D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &bmp);
                    g_cb.thumbs[it.id] = bmp;
                } else bmp = f->second;
            }
            if (bmp) {
                const D2D1_SIZE_F bs = bmp->GetSize(); const float bw = box.right - box.left - 4 * s, k = min(bw / bs.width, bw / bs.height), w2 = bs.width * k / 2, h2 = bs.height * k / 2, mx = (box.left + box.right) / 2;
                rt->DrawBitmap(bmp, D2D1::RectF(mx - w2, cy - h2, mx + w2, cy + h2));
            } else p.Feather(kClipIcon[it.type], box, 17, th.text2, 1.7f);
        }
        const float tx = box.right + 12 * s, tR = pin.left - 8 * s;
        p.Text(ClipTitle(it), D2D1::RectF(tx, cy - 20 * s, tR, cy + 1 * s), 13.5f, th.text);
        p.Text((it.app.empty() ? L"" : it.app + L" · ") + ClipWhen(it.when), D2D1::RectF(tx, cy + 1 * s, tR, cy + 19 * s), 12, th.text2);
        const bool active = over || i == g_cb.sel;
        if (active || it.pin) { const bool hh = pin.top >= top && pin.bottom <= bottom && hit(kCbPin0 + i, pin); if (hh) p.Fill(pin, 9 * s, hov); p.Feather(kClipPin, pin, 15, it.pin ? acc : th.text2, it.pin ? 2.2f : 1.7f); }
        if (active) { const bool hh = del.top >= top && del.bottom <= bottom && hit(kCbDel0 + i, del); if (hh) p.Fill(del, 9 * s, hov); p.Feather(kClipTrash, del, 15, hh ? danger : th.text2, 1.7f); }
    }
    rt->PopAxisAlignedClip();
    if (!n) {
        const std::wstring t = st.items.empty() ? (ClipOn() ? T(L"Nada aqui ainda. Copie algo e ele aparece nesta lista.", L"Nothing here yet. Copy something and it shows up here.", L"Aún no hay nada. Copia algo y aparecerá aquí.")
                                                            : T(L"O histórico está desligado e vazio.", L"The history is off and empty.", L"El historial está apagado y vacío."))
                                                : T(L"Nada encontrado.", L"Nothing found.", L"Nada encontrado.");
        p.Text(t, D2D1::RectF(x, top + 40 * s, R, top + 64 * s), 13.5f, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    if (g_cb.max > 0) p.ScrollBar(D2D1::RectF(W - 10 * s, top, W - 6 * s, bottom), g_cb.scroll / g_cb.max, g_cb.page / (n * rh));

    // rodapé: erro, aviso de desligado ou as teclas
    const D2D1_RECT_F fr = D2D1::RectF(x, bottom, R, H - 4 * s);
    if (!g_cb.msg.empty()) p.Text(g_cb.msg, fr, 12.5f, danger, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    else if (!ClipOn()) {
        r = D2D1::RectF(R - 76 * s, bottom + 5 * s, R, bottom + 33 * s);
        p.Text(T(L"Desligado: o que você copiar agora não entra.", L"Off: what you copy now isn't saved.", L"Apagado: lo que copies ahora no se guarda."), D2D1::RectF(x, bottom, r.left - 8 * s, H - 4 * s), 12, th.text2);
        p.Pill(r, T(L"Ligar", L"Turn on", L"Activar"), hit(kCbTurnOn, r), true, kCbTurnOn);
    } else if (st.Pinned() >= clip::kMaxItems) p.Text(T(L"200 itens fixados: solte ou apague um para guardar os novos.", L"200 pinned items: unpin or delete one to save new ones.", L"200 elementos fijados: suelta o borra uno para guardar los nuevos."), fr, 12, danger);
    else {
        p.Text(T(L"Enter copia · Ctrl+P fixa · Delete apaga", L"Enter copies · Ctrl+P pins · Delete removes", L"Enter copia · Ctrl+P fija · Supr borra"), fr, 12, th.text2);
        p.Text(std::to_wstring(st.items.size()) + T(L" de ", L" of ", L" de ") + std::to_wstring(clip::kMaxItems), fr, 12, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    }
    if (th.neon) p.WindowFrame(D2D1::RectF(0, 0, W, H), th.glass ? 8 * s : 20 * s);
    if (layer) rt->PopLayer();
    rt->SetTransform(D2D1::IdentityMatrix());
    if (!g_cb.surf.End()) { ClipDropThumbs(); InvalidateRect(h, nullptr, FALSE); }
    an.Pump(h, ui::kAnimTick);
}

static void ClipAction(int id) {
    g_cb.msg.clear();
    clip::Store& st = ClipList();
    auto at = [](int i) { return i >= 0 && i < (int)g_cb.shown.size() ? g_cb.shown[(size_t)i] : 0; };
    if (id == kCbClose) CloseClipWindow();
    else if (id == kCbClear) g_cb.ask = !st.items.empty();
    else if (id == kCbClearNo) g_cb.ask = false;
    else if (id == kCbClearYes) { g_cb.ask = false; ++g_clip.gen; st.Clear(); ClipDropThumbs(); ClipChanged(true); }
    else if (id == kCbTurnOn) { WriteDword(L"ClipOn", 1); ClipSync(); if (g_settingsWnd) InvalidateRect(g_settingsWnd, nullptr, FALSE); }
    else if (id >= kCbType0 && id < kCbType0 + 6) { g_cb.type = id - kCbType0 - 1; g_cb.sel = 0; g_cb.scroll = 0; }
    else if (id >= kCbDel0) { if (DWORD i = at(id - kCbDel0)) { auto t = g_cb.thumbs.find(i); if (t != g_cb.thumbs.end()) { if (t->second) t->second->Release(); g_cb.thumbs.erase(t); } st.Remove(i); ClipChanged(true); } }
    else if (id >= kCbPin0) { if (DWORD i = at(id - kCbPin0)) if (clip::Item* it = st.Find(i)) { if (id - kCbPin0 == g_cb.sel) g_cb.follow = i; st.Pin(i, !it->pin); ClipChanged(true); } }
    else if (id >= kCbRow0) { g_cb.sel = id - kCbRow0; if (DWORD i = at(g_cb.sel)) if (ClipCopy(i, g_cb.msg)) CloseClipWindow(); }
}

static LRESULT CALLBACK ClipWndProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    auto find = [](POINT pt) { int id = 0; for (auto& e : g_cb.hits) if (ui::Hit(e.second, pt)) id = e.first; return id; };
    switch (msg) {
    case WM_NCHITTEST: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)}; ScreenToClient(h, &pt);
        return pt.y < 62 * WndScale(h) && !find(pt) ? HTCAPTION : HTCLIENT;
    }
    case WM_MOUSEMOVE: {
        g_cb.mouse = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)}; g_cb.hot = find(g_cb.mouse);
        InvalidateRect(h, nullptr, FALSE);
        TRACKMOUSEEVENT t = {sizeof(t), TME_LEAVE, h, 0}; TrackMouseEvent(&t);
        return 0;
    }
    case WM_MOUSELEAVE: g_cb.hot = 0; g_cb.mouse = {-100000, -100000}; g_cb.down = false; InvalidateRect(h, nullptr, FALSE); return 0;
    case WM_SETCURSOR: if (LOWORD(lp) == HTCLIENT) { SetCursor(LoadCursor(nullptr, g_cb.hot == kCbSearch ? IDC_IBEAM : g_cb.hot ? IDC_HAND : IDC_ARROW)); return TRUE; } break;
    case WM_LBUTTONDOWN: g_cb.down = true; InvalidateRect(h, nullptr, FALSE); return 0;
    case WM_LBUTTONUP: {
        const bool was = g_cb.down; g_cb.down = false;
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        if (was && !g_cb.closing) if (int id = find(pt)) ClipAction(id);
        ClipRepaint();
        return 0;
    }
    case WM_MOUSEWHEEL: g_cb.scroll -= GET_WHEEL_DELTA_WPARAM(wp) / 120.0f * kCbRowH * 2 * WndScale(h); InvalidateRect(h, nullptr, FALSE); return 0;
    case WM_CHAR: {
        const wchar_t c = (wchar_t)wp;
        if (g_cb.ask) return 0;
        if (c == 8) { if (!g_cb.query.empty()) g_cb.query.pop_back(); }
        else if (c == 16) { ClipAction(kCbPin0 + g_cb.sel); ClipRepaint(); return 0; } // Ctrl+P
        else if (c >= 32 && c != 127 && g_cb.query.size() < 100) g_cb.query += c;
        else return 0;
        g_cb.sel = 0; g_cb.scroll = 0; g_cb.msg.clear(); InvalidateRect(h, nullptr, FALSE);
        return 0;
    }
    case WM_KEYDOWN: {
        const int step = max(1, (int)(g_cb.page / (kCbRowH * WndScale(h))) - 1);
        if (wp == VK_ESCAPE) { if (g_cb.ask) g_cb.ask = false; else if (!g_cb.query.empty()) g_cb.query.clear(); else CloseClipWindow(); }
        else if (g_cb.ask) return 0; // apagar tudo só com clique: um Enter distraído não apaga
        else if (wp == VK_RETURN) ClipAction(kCbRow0 + g_cb.sel);
        else if (wp == VK_DELETE) ClipAction(kCbDel0 + g_cb.sel);
        else if (wp == VK_DOWN || wp == VK_UP || wp == VK_NEXT || wp == VK_PRIOR) { g_cb.sel += wp == VK_DOWN ? 1 : wp == VK_UP ? -1 : wp == VK_NEXT ? step : -step; g_cb.reveal = true; }
        else if (wp == VK_TAB) { g_cb.type = (g_cb.type + 1 + ((GetKeyState(VK_SHIFT) & 0x8000) ? 5 : 1)) % 6 - 1; g_cb.sel = 0; g_cb.scroll = 0; }
        else return 0;
        ClipRepaint();
        return 0;
    }
    case WM_TIMER: if (wp == ui::kAnimTick) KillTimer(h, wp); InvalidateRect(h, nullptr, FALSE); return 0; // cursor da busca e "há 2 min"
    case WM_SIZE: g_cb.surf.Resize(LOWORD(lp), HIWORD(lp)); return 0;
    case WM_ERASEBKGND: return 1;
    case WM_PAINT: { PAINTSTRUCT ps; BeginPaint(h, &ps); PaintClip(h); EndPaint(h, &ps); return 0; }
    case WM_CLOSE: if (wp == 1) DestroyWindow(h); else CloseClipWindow(); return 0;
    case WM_DESTROY: ClipDropThumbs(); g_cb.surf.Release(); g_cb = ClipUi(); return 0;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void OpenClipWindow() {
    if (g_lite) return;
    if (g_cb.wnd) { ShowWindow(g_cb.wnd, SW_RESTORE); SetForegroundWindow(g_cb.wnd); return; }
    static bool reg = false;
    if (!reg) {
        WNDCLASSW wc = {}; wc.lpfnWndProc = ClipWndProc; wc.hInstance = g_inst; wc.lpszClassName = L"VizuClipWnd";
        wc.hCursor = LoadCursor(nullptr, IDC_ARROW); wc.hIcon = LoadIcon(g_inst, MAKEINTRESOURCE(1)); RegisterClassW(&wc); reg = true;
    }
    POINT pt; GetCursorPos(&pt);
    const HMONITOR mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi = {sizeof(mi)}; GetMonitorInfoW(mon, &mi);
    UINT dx = 96, dy = 96; GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &dx, &dy);
    const float s = dx / 96.0f;
    const int w = min((int)(560 * s), (int)(mi.rcWork.right - mi.rcWork.left)), hh = min((int)(640 * s), (int)(mi.rcWork.bottom - mi.rcWork.top - 40));
    g_cb.wnd = CreateWindowExW(WS_EX_APPWINDOW, L"VizuClipWnd", T(L"Área de transferência — Vizu", L"Clipboard — Vizu", L"Portapapeles — Vizu"), WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
                               (mi.rcWork.left + mi.rcWork.right - w) / 2, (mi.rcWork.top + mi.rcWork.bottom - hh) / 2, w, hh, nullptr, nullptr, g_inst, nullptr);
    if (!g_cb.wnd) return;
    ui::EnableGlass(g_cb.wnd, g_theme.dark);
    ShowWindow(g_cb.wnd, SW_SHOW); SetForegroundWindow(g_cb.wnd);
    SetTimer(g_cb.wnd, 1, 530, nullptr);
}

// IslandFiles.inc.h - ilha: receber arquivos arrastados (Guardar ou um alvo por formato) e a aba Arquivos.
// Incluído no IslandOpen.inc.h, depois de IsDraw. A conversão é a mesma da conversão rápida (StartJob, em Vizu.cpp).
//
// A ilha guarda só o CAMINHO (ilha-arquivos.txt): o arquivo original nunca é movido, copiado nem apagado por ela.
// Registro: IslandDrop (0/1), receber arquivos arrastados.

struct IslandFile {
    std::wstring path;
    std::shared_ptr<media::Cover> pic; // miniatura (ou ícone do Windows), lida em segundo plano
    bool asked = false, missing = false, sel = false;
};
struct IslandShelf {
    std::vector<IslandFile> v;      // o mais novo fica no fim
    bool loaded = false, formats = false; // formats: escolhendo o formato da conversão
    int skip = 0;                   // quantos dos mais novos a rolagem deixou de fora
    // arrastando por cima da ilha
    std::vector<std::wstring> over;
    int zone = -1;                  // -1 nenhum, 0 Guardar, 1 em diante o formato
    int can = 0;                    // o que IslandConverts disse deles
    bool dragOut = false;
    HWND at = nullptr;              // em qual ilha (há uma por monitor)
};
static IslandShelf g_isf;
enum { kIsFilesShown = 5, kIsFilesMax = 50, kIsFormats = 4 };
static const ops::Format kIsFormat[kIsFormats] = {ops::kPng, ops::kJpg, ops::kPdf, ops::kWebp};

static bool IslandReceives() { return ReadDword(L"IslandDrop", 1) != 0; }
static void IslandRender(bool force);
static void IslandSetOpen(bool open, int tab = -1);
static bool IslandReceiving() { return !g_isf.over.empty() && g_isf.at == g_is.wnd; }

// O que a seleção inteira aceita: 0 nada, 1 só PDF (Word, Excel, PowerPoint), 2 todos os formatos.
static int IslandConverts(const std::vector<std::wstring>& f) {
    if (f.empty()) return 0;
    bool all = true, office = true;
    for (const std::wstring& p : f) {
        const bool file = IsFile(p);
        all &= file && (SelectionKinds({p}) & (kSelImage | kSelPalette | kSelFont)) != 0;
        office &= file && office::IsOfficeDoc(p);
    }
    return all ? 2 : office ? 1 : 0;
}

static void IslandFilesSave() { // grava ao lado e troca no fim: uma falha não apaga a lista antiga
    const std::wstring to = DataPath(L"ilha-arquivos.txt"), tmp = to + L".tmp";
    FILE* f = _wfopen(tmp.c_str(), L"wt, ccs=UTF-8");
    if (!f) return;
    bool ok = true;
    for (const IslandFile& a : g_isf.v) ok &= fwprintf(f, L"%ls\n", a.path.c_str()) >= 0;
    ok &= fclose(f) == 0;
    if (!ok || !MoveFileExW(tmp.c_str(), to.c_str(), MOVEFILE_REPLACE_EXISTING)) DeleteFileW(tmp.c_str());
}
static void IslandFilesLoad() {
    if (g_isf.loaded) return;
    g_isf.loaded = true;
    FILE* f = _wfopen(DataPath(L"ilha-arquivos.txt").c_str(), L"rt, ccs=UTF-8");
    if (!f) return;
    std::vector<wchar_t> line(33000); // caminho longo do Windows: até 32767
    while (g_isf.v.size() < kIsFilesMax && fgetws(line.data(), (int)line.size(), f)) {
        IslandFile a; a.path = line.data();
        while (!a.path.empty() && (a.path.back() == L'\n' || a.path.back() == L'\r')) a.path.pop_back();
        if (!a.path.empty()) g_isf.v.push_back(a);
    }
    fclose(f);
}
static void IslandFilesAdd(const std::vector<std::wstring>& paths) { // os recebidos agora ficam selecionados
    IslandFilesLoad();
    auto& v = g_isf.v;
    for (IslandFile& a : v) a.sel = false;
    for (const std::wstring& p : paths) {
        v.erase(std::remove_if(v.begin(), v.end(), [&](const IslandFile& a) { return !_wcsicmp(a.path.c_str(), p.c_str()); }), v.end());
        IslandFile a; a.path = p; a.sel = true; v.push_back(a);
    }
    if (v.size() > kIsFilesMax) v.erase(v.begin(), v.end() - kIsFilesMax);
    g_isf.skip = 0;
    IslandFilesSave();
}
static std::vector<std::wstring> IslandFilesSel() {
    std::vector<std::wstring> r;
    for (const IslandFile& a : g_isf.v) if (a.sel && !a.missing) r.push_back(a.path);
    return r;
}
static int IslandFilesFirst() { // índice do primeiro cartão à vista
    const int n = (int)g_isf.v.size();
    g_isf.skip = max(0, min(g_isf.skip, n - kIsFilesShown));
    return max(0, n - kIsFilesShown - g_isf.skip);
}

// ---------- miniaturas (em segundo plano: o arquivo pode estar numa rede lenta) ----------
struct IslandPic { std::wstring path; std::shared_ptr<media::Cover> pic; bool missing; };
static void IslandFilesPics(bool recheck) { // recheck: ao abrir, confere de novo se os arquivos existem
    std::vector<std::pair<std::wstring, bool>> ask; // caminho, falta a miniatura
    if (recheck) for (IslandFile& a : g_isf.v) a.asked = false;
    const int first = IslandFilesFirst();
    for (int i = first; i < min((int)g_isf.v.size(), first + kIsFilesShown); ++i)
        if (!g_isf.v[i].asked) { g_isf.v[i].asked = true; ask.push_back({g_isf.v[i].path, !g_isf.v[i].pic}); }
    if (ask.empty()) return;
    HWND to = g_is.wnd;
    std::thread([ask, to] {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        for (const auto& q : ask) {
            auto* r = new IslandPic{q.first, nullptr, false};
            try {
                r->missing = GetFileAttributesW(q.first.c_str()) == INVALID_FILE_ATTRIBUTES;
                if (q.second && !r->missing) {
                    bool alpha = false; int pages = 0;
                    HBITMAP b = conv::CachedThumb(q.first);
                    if (!b && (!IsFile(q.first) || !conv::RenderFile(q.first, 160, 0, &b, &alpha, &pages))) b = conv::IconImage(q.first);
                    BYTE* px = nullptr; UINT w = 0, h = 0;
                    if (b && conv::PixelsOf(b, &px, &w, &h) && w && h) {
                        r->pic = std::make_shared<media::Cover>();
                        r->pic->w = w; r->pic->h = h; r->pic->bgra.assign(px, px + (size_t)w * h * 4);
                    }
                    if (b) DeleteObject(b);
                }
            } catch (...) {} // sem miniatura: fica o desenho do documento
            if (!PostMessageW(to, WM_APP + 72, 0, (LPARAM)r)) delete r;
        }
        CoUninitialize();
    }).detach();
}
static void IslandPicArrived(IslandPic* r) {
    for (IslandFile& a : g_isf.v) if (a.path == r->path) { if (r->pic) a.pic = r->pic; a.missing = r->missing; }
    delete r;
}

// ---------- desenho ----------
static const char* const kIsConv = "M17 1l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 23l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3";

static void IslandFilePic(IsDraw& d, const IslandFile& f, D2D1_RECT_F r) { // cabe inteira em r, sem cortar
    ID2D1Bitmap* bmp = nullptr;
    const float a = d.a * (f.missing ? 0.42f : 1);
    if (f.pic && SUCCEEDED(d.p.rt->CreateBitmap(D2D1::SizeU(f.pic->w, f.pic->h), f.pic->bgra.data(), f.pic->w * 4,
                                                D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &bmp))) {
        const float k = min((r.right - r.left) / f.pic->w, (r.bottom - r.top) / f.pic->h), w = f.pic->w * k, h = f.pic->h * k, cx = (r.left + r.right) / 2, cy = (r.top + r.bottom) / 2;
        d.p.rt->DrawBitmap(bmp, D2D1::RectF(cx - w / 2, cy - h / 2, cx + w / 2, cy + h / 2), a, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        bmp->Release();
        return;
    }
    const float x = (r.left + r.right) / 2 - 21 * d.s; // ainda sem miniatura: folha com a extensão
    D2D1_COLOR_F c = d.c.text; if (f.missing) c.a *= 0.42f;
    d.icon("M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6", x, r.top, 42, c, 1.2f);
    std::wstring e = conv::ExtOf(f.path); if (!e.empty()) e.erase(0, 1);
    CharUpperBuffW(e.data(), (DWORD)e.size());
    d.text(e.substr(0, 4), x, r.top + 20 * d.s, 42 * d.s, 14, 9, c, true, DWRITE_TEXT_ALIGNMENT_CENTER);
}

static float IslandFilesH() { return g_isf.v.empty() ? 132.0f : 128.0f; }

static void IslandFilesPanel(IsDraw& d, float x, float y, float w) {
    const float s = d.s, R = x + w, g = 10 * s, cw = (w - 4 * g) / 5;
    const IsColors& c = d.c;
    ui::Painter& p = d.p;
    if (g_isf.v.empty()) {
        d.empty(x, y, w, 132, kIsIcon[kIgFiles], T(L"Nenhum arquivo guardado", L"No files saved", L"Ningún archivo guardado"),
                IslandReceives() ? T(L"Arraste um arquivo até a ilha.", L"Drag a file onto the island.", L"Arrastra un archivo hasta la isla.")
                                 : T(L"Receber arquivos está desligado nas Configurações.", L"Receiving files is turned off in Settings.", L"Recibir archivos está desactivado en la Configuración."));
        return;
    }
    const int first = IslandFilesFirst(), n = (int)g_isf.v.size();
    for (int i = 0; i < kIsFilesShown && first + i < n; ++i) {
        const IslandFile& f = g_isf.v[first + i];
        const float cx = x + i * (cw + g);
        const D2D1_RECT_F r = D2D1::RectF(cx, y, cx + cw, y + 86 * s), cut = D2D1::RectF(r.right - 28 * s, y + 4 * s, r.right - 4 * s, y + 28 * s);
        const float hc = d.hit(kIhCut0 + i, cut), hv = max(hc, d.hit(kIhFile0 + i, r)); // o x vem antes: fica por cima do cartão
        d.card(r, 14 * s, hv);
        if (f.sel && !f.missing) { const float in = 0.75f * s; p.Stroke(D2D1::RectF(r.left + in, r.top + in, r.right - in, r.bottom - in), 14 * s - in, d.k(c.acc), 1.5f * s); }
        IslandFilePic(d, f, D2D1::RectF(cx + 12 * s, y + 12 * s, cx + cw - 12 * s, y + 54 * s));
        d.text(f.missing ? T(L"Não encontrado", L"Not found", L"No encontrado") : PathFindFileNameW(f.path.c_str()), cx + 8 * s, y + 61 * s, cw - 16 * s, 16, 12, f.missing ? c.text2 : c.text, false, DWRITE_TEXT_ALIGNMENT_CENTER);
        if (hv > 0) {
            p.Fill(cut, 12 * s, d.k(c.bg, hv)); p.Fill(cut, 12 * s, d.k(c.card2, hv * (0.6f + 0.4f * hc)));
            d.icon("M18 6L6 18M6 6l12 12", cut.left + 5.5f * s, cut.top + 5.5f * s, 13, ui::Mix(ui::Rgba(0, 0), c.text, hv), 2);
        }
    }
    // rodapé: quantos, ou os formatos da conversão
    y += 96 * s;
    const std::vector<std::wstring> sel = IslandFilesSel();
    const int can = IslandConverts(sel);
    wchar_t b[96];
    float bx = R;
    if (g_isf.formats && can) {
        for (int i = kIsFormats - 1; i >= 0; --i) if (can == 2 || kIsFormat[i] == ops::kPdf) bx -= d.button(kIhFmt0 + i, ops::Name(kIsFormat[i]), bx, y) + 8 * s;
        wcscpy(b, T(L"Converter para", L"Convert to", L"Convertir a"));
    } else {
        bx -= d.button(kIhClear, T(L"Limpar tudo", L"Clear all", L"Quitar todo"), bx, y) + 8 * s;
        bx -= d.button(can ? kIhConv : 0, T(L"Converter", L"Convert", L"Convertir"), bx, y) + 8 * s;
        const int k = (int)sel.size();
        if (k == 1 && !can) wcscpy(b, T(L"Este tipo não converte", L"This type can't be converted", L"Este tipo no se convierte"));
        else if (k && !can) swprintf(b, 96, T(L"%d selecionados · nem todos convertem", L"%d selected · not all can be converted", L"%d seleccionados · no todos se convierten"), k);
        else if (k && n > kIsFilesShown) swprintf(b, 96, T(L"%d de %d selecionados · role para ver mais", L"%d of %d selected · scroll to see more", L"%d de %d seleccionados · desplaza para ver más"), k, n);
        else if (k) swprintf(b, 96, k == 1 ? T(L"%d selecionado", L"%d selected", L"%d seleccionado") : T(L"%d selecionados", L"%d selected", L"%d seleccionados"), k);
        else if (n > kIsFilesShown) swprintf(b, 96, T(L"%d arquivos · role para ver mais", L"%d files · scroll to see more", L"%d archivos · desplaza para ver más"), n);
        else swprintf(b, 96, n == 1 ? T(L"%d arquivo · clique para escolher", L"%d file · click to select", L"%d archivo · haz clic para elegir") : T(L"%d arquivos · clique para escolher", L"%d files · click to select", L"%d archivos · haz clic para elegir"), n);
    }
    d.text(b, x, y, bx - x, 32, 12, c.text2);
}

// Um arquivo está sobre a ilha: Guardar e um alvo por formato. A posição dos alvos vem de DropTile, a mesma conta que diz onde o cursor está.
static int IslandDropFormats() { return g_isf.can == 2 ? kIsFormats : g_isf.can; }
static ops::Format IslandDropFormat(int zone) { return g_isf.can == 1 ? ops::kPdf : kIsFormat[zone - 1]; }
static void IslandDrawDrop(IsDraw& d, float l, float t, float r, float b) {
    const float s = d.s, all = d.a;
    const int n = IslandDropFormats();
    for (int i = 0; i <= max(1, n); ++i) { // o que não converte mostra um alvo apagado, que explica por quê
        const Tile k = DropTile(i, max(1, n), (r - l) / s);
        const D2D1_RECT_F q = D2D1::RectF(l + k.l * s, t + kTilePad * s, l + k.r * s, b - kTilePad * s);
        if (q.right - q.left < 20 * s || q.bottom - q.top < 20 * s) continue; // ainda crescendo
        const float on = g_is.an.Get(980 + i, g_isf.zone == i ? 1.0f : 0.0f, 140);
        d.a = all * (i && !n ? 0.42f : 1);
        D2D1_COLOR_F tint = d.c.acc; tint.a = 0.14f;
        if (on > 0) d.p.Fill(q, 18 * s, d.k(tint, on));
        if (on < 1) d.dashed(q, 18 * s, d.k(d.c.text2, 1 - on));
        if (on > 0) { const float in = 0.75f * s; d.p.Stroke(D2D1::RectF(q.left + in, q.top + in, q.right - in, q.bottom - in), 18 * s - in, d.k(d.c.acc, on), 1.5f * s); }
        const wchar_t* conv = T(L"Converter", L"Convert", L"Convertir");
        const wchar_t* name = !i ? T(L"Guardar", L"Save", L"Guardar") : n ? ops::Name(IslandDropFormat(i)) : conv;
        const wchar_t* sub = !i ? T(L"Fica na aba Arquivos", L"Stays in the Files tab", L"Queda en Archivos") : n ? conv : T(L"Este tipo não converte", L"This type can't be converted", L"Este tipo no se convierte");
        const float cx = (q.left + q.right) / 2, y = (q.top + q.bottom) / 2 - 37 * s, tw = q.right - q.left - 12 * s;
        d.icon(i ? kIsConv : "M12 3v12M7 10l5 5 5-5M4 21h16", cx - 13 * s, y, 26, ui::Mix(d.c.text, d.c.acc, on), 1.5f);
        d.text(name, cx - tw / 2, y + 36 * s, tw, 20, 14, d.c.text, true, DWRITE_TEXT_ALIGNMENT_CENTER);
        d.text(sub, cx - tw / 2, y + 58 * s, tw, 16, 12, d.c.text2, false, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    d.a = all;
}

static void IslandConvert(const std::vector<std::wstring>& files, ops::Format f, int can) { // cria arquivos novos; o aviso mostra o progresso e o resultado
    jobs::Job j = BaseJob();
    j.format = f;
    if (can == 1) j.action = jobs::kOfficePdf;
    StartJob(files, j, std::wstring(T(L"Convertendo para ", L"Converting to ", L"Convirtiendo a ")) + ops::Name(f));
}

// ---------- receber (IDropTarget) ----------
static void IslandPeek(int ms);
static std::vector<std::wstring> IslandDropFiles(IDataObject* o) {
    std::vector<std::wstring> r;
    FORMATETC f = {CF_HDROP, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    STGMEDIUM m = {};
    if (!o || FAILED(o->GetData(&f, &m))) return r;
    const HDROP h = (HDROP)m.hGlobal;
    const UINT n = min(DragQueryFileW(h, 0xFFFFFFFF, nullptr, 0), (UINT)kIsFilesMax);
    for (UINT i = 0; i < n; ++i) {
        std::wstring p(DragQueryFileW(h, i, nullptr, 0) + 1, 0);
        p.resize(DragQueryFileW(h, i, p.data(), (UINT)p.size()));
        if (!p.empty()) r.push_back(p);
    }
    ReleaseStgMedium(&m);
    return r;
}
class IslandDrop : public IDropTarget {
    LONG ref_ = 1;
    Island* isle_; // a ilha deste monitor
    IDropTargetHelper* help_ = nullptr; // a imagem do arquivo que segue o cursor
    int zoneAt(POINTL q) {
        const RECT& r = g_is.body;
        const float s = GetDpiForWindow(g_is.wnd) / 96.0f * IslandSize() / 100.0f;
        return DropAt((q.x - r.left) / s, (q.y - r.top) / s, (r.right - r.left) / s, (r.bottom - r.top) / s, IslandDropFormats());
    }
    DWORD over(POINTL q, DWORD allowed) { // só copiar ou atalho: nunca "mover", que faria a origem apagar o arquivo
        const int z = g_isf.over.empty() ? -1 : zoneAt(q);
        if (z != g_isf.zone) { g_isf.zone = z; IslandRender(true); }
        return z < 0 ? DROPEFFECT_NONE : allowed & DROPEFFECT_COPY ? DROPEFFECT_COPY : allowed & DROPEFFECT_LINK;
    }
    void end() { g_isf.over.clear(); g_isf.zone = -1; }
public:
    explicit IslandDrop(Island* isle) : isle_(isle) { CoCreateInstance(CLSID_DragDropHelper, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&help_)); }
    virtual ~IslandDrop() { if (help_) help_->Release(); }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override {
        if (id != IID_IUnknown && id != IID_IDropTarget) { *out = nullptr; return E_NOINTERFACE; }
        *out = static_cast<IDropTarget*>(this); AddRef(); return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&ref_); }
    ULONG STDMETHODCALLTYPE Release() override { const LONG n = InterlockedDecrement(&ref_); if (!n) delete this; return n; }
    HRESULT STDMETHODCALLTYPE DragEnter(IDataObject* o, DWORD, POINTL q, DWORD* e) override {
        IslandUse use(isle_);
        end(); g_isf.at = g_is.wnd;
        if (IslandReceives() && !g_isf.dragOut) g_isf.over = IslandDropFiles(o);
        if (!g_isf.over.empty()) {
            g_isf.can = IslandConverts(g_isf.over);
            for (UINT_PTR t : {3, 4}) KillTimer(g_is.wnd, t);
        }
        *e = over(q, *e);
        POINT pt = {q.x, q.y}; if (help_) help_->DragEnter(g_is.wnd, o, &pt, *e);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE DragOver(DWORD, POINTL q, DWORD* e) override {
        IslandUse use(isle_);
        *e = over(q, *e);
        POINT pt = {q.x, q.y}; if (help_) help_->DragOver(&pt, *e);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE DragLeave() override { // saiu ou desistiu: volta para como estava
        IslandUse use(isle_);
        end(); IslandRender(true);
        if (help_) help_->DragLeave();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE Drop(IDataObject* o, DWORD, POINTL q, DWORD* e) override {
        IslandUse use(isle_);
        *e = over(q, *e);
        POINT pt = {q.x, q.y}; if (help_) help_->Drop(o, &pt, *e);
        const int z = g_isf.zone;
        const std::vector<std::wstring> got = g_isf.over;
        end();
        if (*e == DROPEFFECT_NONE || got.empty()) { IslandRender(true); return S_OK; }
        IslandFilesAdd(got); // convertendo ou não, o caminho fica na aba Arquivos
        g_isf.formats = false;
        const bool busy = g_converting;
        if (z > 0) IslandConvert(got, IslandDropFormat(z), g_isf.can); // ocupado: só avisa, e o arquivo espera na aba
        if (z > 0 && !busy) { // fecha e mostra o andamento
            if (g_is.open) IslandSetOpen(false);
            g_is.still = true; // o cursor ainda está em cima: não reabre sozinha
            if (IslandHides()) IslandPeek(2500); else IslandRender(true);
            return S_OK;
        }
        if (g_is.open) { g_is.tabFrom = g_is.tab = kIgFiles; g_is.tabT0 = -1e9; IslandFilesPics(false); IslandRender(true); }
        else IslandSetOpen(true, kIgFiles);
        return S_OK;
    }
};

class IslandDragSource : public IDropSource { // vive na pilha enquanto o arraste dura
public:
    virtual ~IslandDragSource() {}
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override {
        if (id != IID_IUnknown && id != IID_IDropSource) { *out = nullptr; return E_NOINTERFACE; }
        *out = static_cast<IDropSource*>(this); return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return 2; }
    ULONG STDMETHODCALLTYPE Release() override { return 1; }
    HRESULT STDMETHODCALLTYPE QueryContinueDrag(BOOL esc, DWORD keys) override { return esc ? DRAGDROP_S_CANCEL : keys & MK_LBUTTON ? S_OK : DRAGDROP_S_DROP; }
    HRESULT STDMETHODCALLTYPE GiveFeedback(DWORD) override { return DRAGDROP_S_USEDEFAULTCURSORS; }
};
// Levar da ilha para uma pasta ou programa: sempre cópia ou atalho, o original fica onde está.
static void IslandDragOut(int index) {
    if (index < 0 || index >= (int)g_isf.v.size() || g_isf.v[index].missing) return;
    const std::vector<std::wstring> paths = g_isf.v[index].sel ? IslandFilesSel() : std::vector<std::wstring>{g_isf.v[index].path};
    std::vector<PIDLIST_ABSOLUTE> ids;
    for (const std::wstring& p : paths) { PIDLIST_ABSOLUTE i = nullptr; if (SUCCEEDED(SHParseDisplayName(p.c_str(), nullptr, &i, 0, nullptr))) ids.push_back(i); }
    IDataObject* o = nullptr;
    if (!ids.empty() && SUCCEEDED(SHCreateDataObject(nullptr, (UINT)ids.size(), (PCUITEMID_CHILD_ARRAY)ids.data(), nullptr, IID_PPV_ARGS(&o)))) {
        DWORD e = 0;
        g_isf.dragOut = g_is.menu = true; // a ilha fica aberta e não recebe o próprio arquivo
        IslandDragSource src;
        SHDoDragDrop(g_is.wnd, o, &src, DROPEFFECT_COPY | DROPEFFECT_LINK, &e);
        g_isf.dragOut = g_is.menu = false;
        o->Release();
    }
    for (PIDLIST_ABSOLUTE i : ids) CoTaskMemFree(i);
}

static bool IslandFilesAct(int id) { // cliques da aba; false = não é daqui
    auto& v = g_isf.v;
    const int first = IslandFilesFirst();
    if (id >= kIhFile0 && id < kIhFile0 + kIsFilesShown) {
        const int i = first + id - kIhFile0;
        if (i < (int)v.size() && !v[i].missing) v[i].sel = !v[i].sel;
    } else if (id >= kIhCut0 && id < kIhCut0 + kIsFilesShown) {
        const int i = first + id - kIhCut0;
        if (i < (int)v.size()) { v.erase(v.begin() + i); IslandFilesSave(); }
    } else if (id == kIhClear) { v.clear(); g_isf.formats = false; IslandFilesSave(); }
    else if (id == kIhConv) g_isf.formats = true;
    else if (id >= kIhFmt0 && id < kIhFmt0 + kIsFormats) {
        const std::vector<std::wstring> sel = IslandFilesSel();
        const int can = IslandConverts(sel);
        const ops::Format f = kIsFormat[id - kIhFmt0];
        g_isf.formats = false;
        if (can) IslandConvert(sel, f, can);
    } else return false;
    IslandFilesPics(false);
    IslandRender(true);
    return true;
}

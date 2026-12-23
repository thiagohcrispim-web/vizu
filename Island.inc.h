// Island.inc.h - ilha no topo da tela, fechada: hora e data ou a atividade ao vivo (foco, compromisso ou música).
// Protótipo aprovado: docs/design/prototipo/Configuracoes-e-Ilha.html. Aberta e recebendo arquivos: próximas etapas.
// Incluído no Widgets.inc.h depois do MusicUi.inc.h (usa MusicPick, MusicCover e WidgetPresent).
//
// Registro: Island (0/1), IslandForm (0 Notch, 1 Pílula), IslandSize (80 a 120), IslandLive (0/1).
// São duas janelas: a de baixo só tem a sombra e deixa o clique passar; a de cima tem a ilha.

enum { kIsNone, kIsClock, kIsFocus, kIsEvent, kIsMusic };
struct Island {
    HWND wnd = nullptr, shadow = nullptr;
    ui::Anim an;
    int kind = kIsNone;             // o que está na tela
    double kindT0 = 0;              // quando trocou (o conteúdo novo entra esmaecendo)
    std::wstring drawn;             // assinatura do último desenho: igual = não redesenha
    std::wstring shadowDrawn;
    ULONGLONG playedAt = 0;         // última vez que a música estava tocando
    bool hidden = false;            // programa em tela cheia
};
static Island g_is;

static bool IslandOn() { return !g_lite && ReadDword(L"Island", 0) != 0; }
static bool IslandLive() { return ReadDword(L"IslandLive", 1) != 0; }
static int IslandSize() { return (int)max(80ul, min(120ul, (unsigned long)ReadDword(L"IslandSize", 100))); }
static bool IslandPill() { return ReadDword(L"IslandForm", 0) == 1; }
static bool IslandOnMonitor(HMONITOR m) { return g_is.wnd && m == MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY); }

// O motor de música serve ao widget e à ilha: fica ligado enquanto um dos dois precisar.
static void MusicSync() {
    if (g_wd[kWMusic].wnd || (g_is.wnd && IslandLive())) g_music.Start();
    else g_music.Stop();
}

// Contorno da ilha. Notch: colado na borda, com as curvas de encontro de 12 px. Pílula: solto da borda.
static ID2D1PathGeometry* IslandShape(ID2D1RenderTarget* rt, float l, float t, float r, float b, float rad, float ear) {
    ID2D1Factory* f = nullptr; rt->GetFactory(&f);
    if (!f) return nullptr;
    ID2D1PathGeometry* g = nullptr; ID2D1GeometrySink* k = nullptr;
    // Quarto de volta em Bézier: sai de `from` na direção de `via` (o canto) e chega em `to`.
    auto arc = [&](float fx, float fy, float vx, float vy, float x, float y) {
        const float K = 0.5523f;
        k->AddBezier(D2D1::BezierSegment(D2D1::Point2F(fx + (vx - fx) * K, fy + (vy - fy) * K), D2D1::Point2F(x + (vx - x) * K, y + (vy - y) * K), D2D1::Point2F(x, y)));
    };
    if (SUCCEEDED(f->CreatePathGeometry(&g)) && SUCCEEDED(g->Open(&k))) {
        k->BeginFigure(D2D1::Point2F(l - ear, t), D2D1_FIGURE_BEGIN_FILLED);
        arc(l - ear, t, l, t, l, t + ear);
        k->AddLine(D2D1::Point2F(l, b - rad)); arc(l, b - rad, l, b, l + rad, b);
        k->AddLine(D2D1::Point2F(r - rad, b)); arc(r - rad, b, r, b, r, b - rad);
        k->AddLine(D2D1::Point2F(r, t + ear)); arc(r, t + ear, r, t, r + ear, t);
        k->EndFigure(D2D1_FIGURE_END_OPEN); // preenche fechado, mas o fio não passa pela borda da tela
        k->Close();
    }
    if (k) k->Release();
    f->Release();
    return g;
}

static void IslandShadow(LONG px, LONG py, UINT Wt, UINT Ht, float w, float h, float top, float rad, float s) {
    const bool strong = g_theme.neon;
    wchar_t sig[120]; swprintf(sig, 120, L"%ld %ld %u %u %.1f %.1f %.1f %d", px, py, Wt, Ht, w, h, top, (int)strong);
    if (g_is.shadowDrawn == sig) return;
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    cv.rt->Clear(D2D1::ColorF(0, 0));
    ui::Tokens tk = ui::MakeTokens(g_theme);
    ui::Painter p(cv.rt, g_dw, g_theme, tk, s);
    const int N = 30; // camadas concêntricas: a soma imita o desfoque de 22 px (mais peso no meio, some nas pontas)
    const float cx = Wt / 2.0f, blur = 22 * s, dy = 10 * s;
    for (int i = 0; i < N; ++i) {
        float e = blur * (1 - 2.0f * i / (N - 1)); // de 22 px para fora até 22 px para dentro
        if (w / 2 + e <= 0 || h / 2 + e <= 0) break;
        p.Fill(D2D1::RectF(cx - w / 2 - e, top + dy - e, cx + w / 2 + e, top + dy + h + e), max(2.0f, rad + e), ui::Rgba(0x000000, (strong ? 0.8f : 0.32f) * 1.57f / N * sinf(3.14159f * (i + 0.5f) / N)));
    }
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    Widget tmp; tmp.wnd = g_is.shadow;
    WidgetPresent(tmp, bmp, px, py, Wt, Ht);
    g_is.shadowDrawn = sig;
}

static void IslandRender(bool force) {
    Island& n = g_is;
    if (!n.wnd || n.hidden) return;
    n.an.Frame();
    // ---------- o que mostrar: foco, compromisso em até 15 min, música, compromisso na próxima hora, relógio ----------
    int kind = kIsClock;
    std::wstring mid, right;
    media::Snapshot snap;
    const media::Player* pl = nullptr;
    SYSTEMTIME now; GetLocalTime(&now);
    wchar_t b[64];
    if (IslandLive()) {
        AgendaItem ev; LONGLONG mins = 0;
        const bool soon = g_clock.agendaOn && AgendaNext(&ev, &mins);
        snap = g_music.Get(); pl = MusicPick(snap);
        if (pl && pl->playing()) n.playedAt = GetTickCount64();
        const bool music = pl && n.playedAt && GetTickCount64() - n.playedAt < 60000; // pausada: fica mais 1 minuto
        if (g_clock.on && g_clock.phase) {
            kind = kIsFocus;
            mid = g_clock.phase == 1 ? T(L"Foco", L"Focus", L"Foco") : T(L"Pausa", L"Break", L"Pausa");
            ULONGLONG left = (ClockLeft() + 999) / 1000;
            swprintf(b, 64, L"%llu:%02llu", left / 60, left % 60); right = b;
        } else if (soon && (mins <= 15 || !music)) {
            kind = kIsEvent; mid = ev.title;
            if (mins) { swprintf(b, 64, L"%lld min", mins); right = b; } else right = T(L"Agora", L"Now", L"Ahora");
        } else if (music) {
            kind = kIsMusic;
            mid = pl->title.empty() ? MusicAppName(pl->app) : pl->title;
        }
    }
    if (kind == kIsClock) {
        swprintf(b, 64, L"%02d:%02d", now.wHour, now.wMinute); mid = b;
        std::wstring d = WeekName(now.wDayOfWeek, true); // "QUA" vira "Qua"
        if (d.size() > 1) CharLowerBuffW(&d[1], (DWORD)d.size() - 1);
        right = d + L" " + std::to_wstring(now.wDay);
    }
    const bool playing = kind == kIsMusic && pl->playing();
    if (kind != n.kind) { n.kindT0 = n.kind == kIsNone ? -1e9 : n.an.now; n.kind = kind; }

    // ---------- medidas ----------
    const float s = GetDpiForWindow(n.wnd) / 96.0f * IslandSize() / 100.0f;
    const bool pill = IslandPill();
    const float w = n.an.Get(1, kind == kIsClock ? 184.0f : 272.0f, 300, false, true) * s, h = 34 * s;
    const float in = n.an.reduced ? min(1.0f, (float)((n.an.now - n.kindT0) / 150)) : max(0.0f, min(1.0f, (float)((n.an.now - n.kindT0 - 90) / 240)));
    const bool moving = n.an.busy || in < 1;
    const bool bars = playing && !n.an.reduced; // as barrinhas andam
    if (moving || bars) SetTimer(n.wnd, 2, moving ? 15 : 40, nullptr);
    else KillTimer(n.wnd, 2); // parado: só o relógio de 1 s

    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY), &mi);
    std::wstring sig = std::to_wstring(kind) + L"|" + mid + L"|" + right + L"|" + std::to_wstring((int)pill) + std::to_wstring((int)playing) + L"|" + std::to_wstring(s)
        + L"|" + std::to_wstring(mi.rcWork.left + mi.rcWork.right) + L"," + std::to_wstring(mi.rcWork.top) + L"|" + std::to_wstring((size_t)(pl ? pl->cover.get() : nullptr));
    if (!force && !moving && !bars && sig == n.drawn) return;
    n.drawn = moving ? L"" : sig;

    // ---------- desenho (janela de tamanho fixo: só a ilha dentro dela muda de largura) ----------
    const float mx = 36 * s, top = pill ? 10 * s : 0;
    const UINT Wt = (UINT)ceilf(272 * s + 2 * mx), Ht = (UINT)ceilf(top + h + 34 * s);
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    ui::Theme th = g_theme;
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, th, tk, s);
    const D2D1_COLOR_F bg = ui::Rgba(th.neon ? 0x0E0F12 : th.classic ? 0x1B1E23 : th.dark ? 0x17171A : 0xFFFFFF);
    const D2D1_COLOR_F edge = th.neon ? ui::Rgba(0xFFFFFF, 0.55f) : th.dark ? ui::Rgba(0xFFFFFF, 0.28f) : ui::Rgba(0x000000, 0.40f);
    const float l = (Wt - w) / 2, r = l + w, bot = top + h, rad = (pill ? 17 : 15) * s;
    if (pill) { D2D1_RECT_F q = D2D1::RectF(l, top, r, bot); p.Fill(q, rad, bg); p.Stroke(q, rad, edge, 0.8f * s); }
    else if (ID2D1PathGeometry* g = IslandShape(rt, l, 0, r, bot, rad, 12 * s)) {
        ID2D1SolidColorBrush* br = nullptr;
        if (SUCCEEDED(rt->CreateSolidColorBrush(bg, &br))) { rt->FillGeometry(g, br); br->SetColor(edge); rt->DrawGeometry(g, br, 0.8f * s); br->Release(); }
        g->Release();
    }
    if (th.neon) { // Crispy: fio de luz embaixo, que some nas pontas
        D2D1_COLOR_F c0 = th.accent, c1 = th.accent; c0.a = 0; c1.a = 0.75f;
        D2D1_GRADIENT_STOP st[3] = {{0, c0}, {0.5f, c1}, {1, c0}};
        ID2D1GradientStopCollection* sc = nullptr; ID2D1LinearGradientBrush* lb = nullptr;
        if (SUCCEEDED(rt->CreateGradientStopCollection(st, 3, &sc))) {
            rt->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties(D2D1::Point2F(l + w * 0.12f, 0), D2D1::Point2F(r - w * 0.12f, 0)), sc, &lb);
            sc->Release();
        }
        if (lb) { p.FillBrush(D2D1::RectF(l + w * 0.12f, bot - 1 * s, r - w * 0.12f, bot), 0, lb); lb->Release(); }
    }
    D2D1_COLOR_F text = th.text, text2 = th.text2, acc = th.accent, dot = ui::Rgba(0xFF6633);
    text.a *= in; text2.a *= in; acc.a *= in; dot.a *= in;
    const float cy = top + h / 2;
    float x0 = l + 14 * s, x1 = r - 14 * s; // o texto do meio fica entre o que há dos dois lados
    if (kind == kIsClock) { p.Fill(D2D1::RectF(x0, cy - 3 * s, x0 + 7 * s, cy + 3 * s), 3 * s, dot); x0 += 7 * s; }
    else if (kind == kIsMusic) {
        D2D1_RECT_F q = D2D1::RectF(x0, cy - 11 * s, x0 + 22 * s, cy + 11 * s);
        if (in > 0.5f) MusicCover(p, *pl, q, 4.8f * s, ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, 0.12f), text);
        x0 += 22 * s;
    } else {
        p.Feather(kind == kIsFocus ? "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0"
                                   : "M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM16 2v4M8 2v4M3 10h18",
                  D2D1::RectF(x0, top, x0 + 17 * s, bot), 16.5f * s, text, 1.8f);
        x0 += 17 * s;
    }
    if (kind == kIsMusic) { // barrinhas: só andam tocando e com as animações do Windows ligadas
        x1 -= 16 * s;
        for (int i = 0; i < 4; ++i) {
            static const float ph[4] = {0, 500, 250, 700};
            double k = fmod(n.an.now + ph[i], 1800.0) / 900.0; if (k > 1) k = 2 - k;
            float hh = 14 * s * (playing ? n.an.reduced ? 0.65f : 0.3f + 0.7f * (float)(k * k * (3 - 2 * k)) : 0.3f), bx = x1 + i * 4.5f * s;
            p.Fill(D2D1::RectF(bx, cy - hh / 2, bx + 2.5f * s, cy + hh / 2), 1.2f * s, playing ? acc : text2);
        }
    } else {
        const auto wt = kind == kIsClock ? DWRITE_FONT_WEIGHT_NORMAL : DWRITE_FONT_WEIGHT_MEDIUM;
        float rw = p.Measure(right, 12.5f, wt) + 1 * s;
        p.Text(right, D2D1::RectF(x1 - rw, top, x1 + 1 * s, bot), 12.5f, kind == kIsClock ? text2 : text, wt, DWRITE_TEXT_ALIGNMENT_TRAILING);
        x1 -= rw;
    }
    p.Text(mid, D2D1::RectF(x0 + 10 * s, top, x1 - 10 * s, bot), 12.5f, text, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    const LONG px = (mi.rcWork.left + mi.rcWork.right) / 2 - (LONG)Wt / 2, py = mi.rcWork.top;
    IslandShadow(px, py, Wt, Ht, w, h, top, rad, s);
    Widget tmp; tmp.wnd = n.wnd;
    WidgetPresent(tmp, bmp, px, py, Wt, Ht);
}

// Some em tela cheia (vídeo, jogo, apresentação) e volta depois.
static void IslandVisible() {
    Island& n = g_is;
    bool hide = FullscreenOn(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY));
    if (hide == n.hidden) return;
    n.hidden = hide;
    if (hide) { KillTimer(n.wnd, 2); ShowWindow(n.wnd, SW_HIDE); ShowWindow(n.shadow, SW_HIDE); return; }
    IslandRender(true);
    for (HWND w : {n.shadow, n.wnd}) SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

static void IslandEnable(bool on);
static LRESULT CALLBACK IslandProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (h != g_is.wnd) return DefWindowProcW(h, msg, wp, lp);
    switch (msg) {
    case WM_TIMER: if (wp == 1) IslandVisible(); IslandRender(false); return 0;
    case WM_SETCURSOR: SetCursor(LoadCursor(nullptr, IDC_ARROW)); return TRUE;
    case WM_RBUTTONUP: {
        POINT pt; GetCursorPos(&pt);
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 1, T(L"Configurações", L"Settings", L"Configuración"));
        AppendMenuW(m, MF_STRING, 2, T(L"Ocultar a ilha", L"Hide the island", L"Ocultar la isla"));
        SetForegroundWindow(h);
        int cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, nullptr);
        DestroyMenu(m);
        if (cmd == 1) OpenSettings();
        else if (cmd == 2) { WriteDword(L"Island", 0); PostMessageW(h, WM_APP + 70, 0, 0); } // fecha fora do laço do menu
        return 0;
    }
    case WM_APP + 70: IslandEnable(false); return 0;
    case WM_DISPLAYCHANGE: case WM_SETTINGCHANGE: case WM_DPICHANGED: IslandRender(true); break;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void IslandEnable(bool on) {
    Island& n = g_is;
    if (on == (n.wnd != nullptr)) { MusicSync(); IslandRender(true); return; }
    if (!on) {
        HWND w = n.wnd, sh = n.shadow;
        n = Island();
        DestroyWindow(w); DestroyWindow(sh);
    } else {
        static bool reg = false;
        if (!reg) { WNDCLASSW wc = {}; wc.lpfnWndProc = IslandProc; wc.hInstance = g_inst; wc.lpszClassName = L"VizuIsland"; RegisterClassW(&wc); reg = true; }
        const DWORD ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE;
        n = Island();
        n.shadow = CreateWindowExW(ex | WS_EX_TRANSPARENT, L"VizuIsland", L"", WS_POPUP, 0, 0, 10, 10, nullptr, nullptr, g_inst, nullptr);
        n.wnd = CreateWindowExW(ex, L"VizuIsland", L"Vizu", WS_POPUP, 0, 0, 10, 10, n.shadow, nullptr, g_inst, nullptr); // dona = sombra: a ilha fica sempre por cima dela
        IslandRender(true);
        ShowWindow(n.shadow, SW_SHOWNOACTIVATE); ShowWindow(n.wnd, SW_SHOWNOACTIVATE);
        SetTimer(n.wnd, 1, 1000, nullptr);
    }
    MusicSync();
    NotchRender(); // o trilho de IA no topo abre espaço para a ilha
}

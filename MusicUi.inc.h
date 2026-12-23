// MusicUi.inc.h - widget de música (fase 3): cartão flutuante e versão anexada à barra de tarefas.
// Desenho: docs/widget-musica-prototipo.html. Dados: media::Engine (Media.inc.h), que atualiza a cada 1 s numa thread própria.
// Incluído no Widgets.inc.h (usa Widget, WidgetPresent, TaskbarRect, ClText...).
//
// Regiões clicáveis (wd.rItems): 0 anterior, 1 tocar/pausar, 2 próxima, 3 barra de posição, 4 barrinhas (troca de player),
// 10+i chips dos players. wd.hot = índice + 1.

static media::Engine g_music;
static std::wstring g_musicSel;     // player escolhido pelo usuário (vazio = o atual do Windows)
enum { kMPrev, kMPlay, kMNext, kMSeek, kMWho, kMChip = 10 };

// Player que o widget mostra: o escolhido, se ainda estiver aberto; senão o atual do Windows.
static const media::Player* MusicPick(const media::Snapshot& s) {
    for (const media::Player& p : s.players) if (!g_musicSel.empty() && p.app == g_musicSel) return &p;
    return s.now();
}

// Nome curto do player a partir do AppUserModelId (Spotify.exe -> Spotify; MSEdge -> Edge).
static std::wstring MusicAppName(const std::wstring& app) {
    std::wstring n = app;
    size_t bang = n.find(L'!'); if (bang != std::wstring::npos) n = n.substr(bang + 1);   // pacote da Store: ...!App
    size_t sl = n.find_last_of(L"\\/"); if (sl != std::wstring::npos) n = n.substr(sl + 1);
    if (n.size() > 4 && !_wcsicmp(n.c_str() + n.size() - 4, L".exe")) n.resize(n.size() - 4);
    if (!_wcsicmp(n.c_str(), L"MSEdge")) return L"Edge";
    if (!_wcsicmp(n.c_str(), L"Chrome")) return L"Chrome";
    if (!_wcsicmp(n.c_str(), L"App") || n.empty()) return T(L"Player", L"Player", L"Reproductor");
    if (n.size() > 18) n.resize(18);
    return n;
}

static std::wstring MusicTime(INT64 t) {
    long s = (long)(t / 10000000);
    wchar_t b[16]; swprintf(b, 16, L"%ld:%02ld", s / 60, s % 60);
    return b;
}

// Triângulos e barras cheios (os ícones Feather são contornos).
static void MusicShape(ui::Painter& p, const D2D1_POINT_2F* pts, int n, D2D1_COLOR_F c) {
    ID2D1Factory* f = nullptr; p.rt->GetFactory(&f);
    ID2D1PathGeometry* g = nullptr; ID2D1GeometrySink* sk = nullptr; ID2D1SolidColorBrush* b = nullptr;
    if (f && SUCCEEDED(f->CreatePathGeometry(&g)) && SUCCEEDED(g->Open(&sk))) {
        sk->BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
        for (int i = 1; i < n; ++i) sk->AddLine(pts[i]);
        sk->EndFigure(D2D1_FIGURE_END_CLOSED);
        sk->Close();
        if (SUCCEEDED(p.rt->CreateSolidColorBrush(c, &b))) { p.rt->FillGeometry(g, b); b->Release(); }
    }
    if (sk) sk->Release();
    if (g) g->Release();
    if (f) f->Release();
}
// kind: 0 anterior, 1 tocar, 2 pausar, 3 próxima. Centrado em (cx, cy), tamanho d.
static void MusicGlyph(ui::Painter& p, int kind, float cx, float cy, float d, D2D1_COLOR_F c) {
    float h = d / 2;
    if (kind == 1) { D2D1_POINT_2F t[] = {{cx - h * 0.7f, cy - h}, {cx + h, cy}, {cx - h * 0.7f, cy + h}}; MusicShape(p, t, 3, c); return; }
    if (kind == 2) { p.Fill(D2D1::RectF(cx - h * 0.8f, cy - h, cx - h * 0.2f, cy + h), d * 0.06f, c); p.Fill(D2D1::RectF(cx + h * 0.2f, cy - h, cx + h * 0.8f, cy + h), d * 0.06f, c); return; }
    float dir = kind == 3 ? 1.0f : -1.0f;
    D2D1_POINT_2F t[] = {{cx - dir * h * 0.75f, cy - h * 0.85f}, {cx + dir * h * 0.45f, cy}, {cx - dir * h * 0.75f, cy + h * 0.85f}};
    MusicShape(p, t, 3, c);
    float bx = cx + dir * h * 0.5f;
    p.Fill(D2D1::RectF(min(bx, bx + dir * h * 0.28f), cy - h * 0.85f, max(bx, bx + dir * h * 0.28f), cy + h * 0.85f), d * 0.04f, c);
}

// Capa com cantos arredondados; sem capa, um quadrado com uma nota musical.
static void MusicCover(ui::Painter& p, const media::Player& pl, D2D1_RECT_F r, float rad, D2D1_COLOR_F empty, D2D1_COLOR_F icon, float alpha = 1) {
    ID2D1Bitmap* bmp = nullptr;
    ID2D1BitmapBrush* br = nullptr;
    if (pl.cover && pl.cover->w && pl.cover->h &&
        SUCCEEDED(p.rt->CreateBitmap(D2D1::SizeU(pl.cover->w, pl.cover->h), pl.cover->bgra.data(), pl.cover->w * 4,
                                     D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &bmp)) &&
        SUCCEEDED(p.rt->CreateBitmapBrush(bmp, &br))) {
        // Preenche o quadrado cortando o excesso (capa de vídeo 16:9 fica centralizada).
        float rw = r.right - r.left, rh = r.bottom - r.top;
        float sc = max(rw / pl.cover->w, rh / pl.cover->h);
        float ox = r.left + (rw - pl.cover->w * sc) / 2, oy = r.top + (rh - pl.cover->h * sc) / 2;
        br->SetTransform(D2D1::Matrix3x2F::Scale(sc, sc) * D2D1::Matrix3x2F::Translation(ox, oy));
        br->SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        br->SetOpacity(alpha);
        p.FillBrush(r, rad, br);
    } else {
        p.Fill(r, rad, empty);
        float u = (r.bottom - r.top) / 24, cx = (r.left + r.right) / 2, cy = (r.top + r.bottom) / 2; // nota musical
        p.Fill(D2D1::RectF(cx - 5 * u, cy + 1 * u, cx + 1 * u, cy + 7 * u), 3 * u, icon);
        p.Fill(D2D1::RectF(cx - 0.5f * u, cy - 7 * u, cx + 1 * u, cy + 4 * u), 0.5f * u, icon);
        p.Fill(D2D1::RectF(cx - 0.5f * u, cy - 7 * u, cx + 5 * u, cy - 4.5f * u), 1 * u, icon);
    }
    if (br) br->Release();
    if (bmp) bmp->Release();
}

// Dica ao passar o mouse na versão anexada (título, artista, player e tempo). Tooltip padrão do Windows,
// presa à janela do widget: some junto com ela.
static HWND g_musicTip = nullptr, g_musicTipOwner = nullptr;
static std::wstring g_musicTipText;
static void MusicTip(Widget& wd, const std::wstring& text) {
    if (g_musicTip && text == g_musicTipText && g_musicTipOwner == wd.wnd && IsWindow(g_musicTip)) return; // nada mudou (a animação redesenha várias vezes por segundo)
    g_musicTipText = text;
    if (g_musicTip && (g_musicTipOwner != wd.wnd || !IsWindow(g_musicTip))) g_musicTip = nullptr; // a janela do widget foi recriada
    if (text.empty()) { if (g_musicTip) { DestroyWindow(g_musicTip); g_musicTip = nullptr; } return; }
    TOOLINFOW ti = {};
    ti.cbSize = sizeof(ti); ti.uFlags = TTF_IDISHWND | TTF_SUBCLASS; ti.hwnd = wd.wnd; ti.uId = (UINT_PTR)wd.wnd;
    ti.lpszText = (LPWSTR)text.c_str();
    if (!g_musicTip) {
        INITCOMMONCONTROLSEX ic = {sizeof(ic), ICC_WIN95_CLASSES}; InitCommonControlsEx(&ic);
        g_musicTip = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, TOOLTIPS_CLASSW, nullptr, WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP,
                                     CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, wd.wnd, nullptr, g_inst, nullptr);
        if (!g_musicTip) return;
        g_musicTipOwner = wd.wnd;
        SendMessageW(g_musicTip, TTM_SETMAXTIPWIDTH, 0, 420);
        SendMessageW(g_musicTip, TTM_ADDTOOLW, 0, (LPARAM)&ti);
    } else SendMessageW(g_musicTip, TTM_UPDATETIPTEXTW, 0, (LPARAM)&ti); // atualiza o tempo mesmo com a dica aberta
}

// Janela sem nada para mostrar (anexado e nada tocando): some da barra.
static void MusicHide(Widget& wd) {
    fmt::Canvas cv(1, 1);
    if (!cv.rt) return;
    cv.rt->Clear(D2D1::ColorF(0, 0));
    HBITMAP bmp = nullptr;
    if (SUCCEEDED(cv.Finish(&bmp)) && bmp) { RECT r; GetWindowRect(wd.wnd, &r); WidgetPresent(wd, bmp, r.left, r.top, 1, 1); }
    wd.rItems.clear();
}

// Anexado à barra: barrinhas (estado e troca de player), anterior, tocar/pausar, próxima e um fio de progresso.
static void MusicRenderDocked(Widget& wd, const RECT& tb, media::Snapshot snap) {
    const media::Player* pl = MusicPick(snap);
    // Some da barra só depois de 3 leituras seguidas sem player (~3 s): uma consulta que falha ou demora não pisca o widget.
    static int emptyRuns = 0;
    static media::Snapshot lastGood;
    if (!pl) {
        if (++emptyRuns < 3 && MusicPick(lastGood)) { snap = lastGood; pl = MusicPick(snap); }
        else { MusicTip(wd, L""); MusicHide(wd); KillTimer(wd.wnd, 3); return; }
    } else { emptyRuns = 0; lastGood = snap; }
    {
        std::wstring tip = pl->title.empty() ? T(L"Sem título", L"Untitled", L"Sin título") : pl->title;
        tip += L"\n" + (pl->artist.empty() ? MusicAppName(pl->app) : pl->artist + L" · " + MusicAppName(pl->app));
        tip += L"\n" + (pl->duration ? MusicTime(pl->position) + L" / " + MusicTime(pl->duration) : std::wstring(T(L"Ao vivo", L"Live", L"En vivo")));
        if (snap.players.size() > 1) tip += T(L"\nClique nas barrinhas para trocar de player", L"\nClick the bars to switch player", L"\nHaz clic en las barras para cambiar de reproductor");
        MusicTip(wd, tip);
    }
    float s = (tb.bottom - tb.top) / 48.0f;
    bool dk = TaskbarDark();
    D2D1_COLOR_F text = dk ? ui::Rgba(0xFFFFFF, 0.95f) : ui::Rgba(0x1D1D1F), off = dk ? ui::Rgba(0xFFFFFF, 0.32f) : ui::Rgba(0x000000, 0.3f);
    // Cor do tema escolhido (Crispy: a cor neon; Windows: a cor de destaque; Classic: laranja). Se ela sumir na barra
    // (tema Claro tem destaque quase preto; numa barra escura não aparece), usa a cor do texto da barra.
    D2D1_COLOR_F hi = g_theme.accent;
    float lum = 0.2126f * hi.r + 0.7152f * hi.g + 0.0722f * hi.b;
    if (dk ? lum < 0.28f : lum > 0.78f) hi = text;
    D2D1_COLOR_F hover = ui::Rgba(dk ? 0xFFFFFF : 0x000000, 0.1f);
    float B = 30 * s, G = 2 * s;
    UINT Wt = (UINT)(4 * B + 3 * G + 8 * s), Ht = (UINT)((tb.bottom - tb.top) * 0.86f);
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    ui::Tokens tk = ui::MakeTokens(g_theme);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, g_theme, tk, s);
    p.Fill(D2D1::RectF(0, 0, (float)Wt, (float)Ht), 8 * s, wd.hot ? ui::Rgba(dk ? 0xFFFFFF : 0x000000, 0.06f) : ui::Rgba(0x000000, 0.006f)); // quase invisível: o clique funciona
    float cy = Ht / 2.0f - 1.5f * s, x = 4 * s;
    wd.rItems.assign(5, D2D1::RectF(0, 0, 0, 0));
    // barrinhas: altura segue o tempo quando está tocando (anima a cada atualização de 1 s)
    D2D1_RECT_F who = D2D1::RectF(x, cy - B / 2, x + B, cy + B / 2);
    wd.rItems[kMWho] = who;
    if (wd.hot == kMWho + 1 && snap.players.size() > 1) p.Fill(who, 6 * s, hover);
    // Barrinhas: ondas suaves com velocidades diferentes, redesenhadas ~25 vezes por segundo enquanto toca.
    // "Efeitos de animação" desligado no Windows: param em alturas fixas.
    BOOL anim = TRUE; SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &anim, 0);
    double t = GetTickCount64() / 1000.0;
    static const double kSpeed[3] = {5.1, 7.3, 6.2}, kPhase[3] = {0.0, 1.7, 3.4};
    for (int i = 0; i < 3; ++i) {
        double wave = anim ? 0.5 + 0.5 * std::sin(t * kSpeed[i] + kPhase[i]) * (0.75 + 0.25 * std::sin(t * 1.3 + i)) : (i == 1 ? 0.9 : 0.55);
        float hh = (pl->playing() ? (float)(0.25 + 0.75 * wave) : 0.33f) * 12 * s, bx = who.left + 9 * s + i * 5 * s;
        p.Fill(D2D1::RectF(bx, cy + 6 * s - hh, bx + 3 * s, cy + 6 * s), 1 * s, pl->playing() ? hi : off);
    }
    if (snap.players.size() > 1) { // número de players: clique troca
        wchar_t n[8]; swprintf(n, 8, L"%zu", min(snap.players.size(), (size_t)9));
        D2D1_RECT_F dot = D2D1::RectF(who.right - 11 * s, who.top + 2 * s, who.right - 1 * s, who.top + 12 * s);
        p.Fill(dot, 5 * s, text);
        ClText(p, n, D2D1::RectF(dot.left, dot.top - 1 * s, dot.right, dot.bottom), 8, dk ? ui::Rgba(0x111111) : ui::Rgba(0xFFFFFF), DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    x += B + G;
    bool en[3] = {pl->can.prev, pl->can.toggle || pl->can.play || pl->can.pause, pl->can.next};
    int glyph[3] = {0, pl->playing() ? 2 : 1, 3};
    for (int i = 0; i < 3; ++i) {
        D2D1_RECT_F r = D2D1::RectF(x, cy - B / 2, x + B, cy + B / 2);
        wd.rItems[i] = r;
        if (en[i] && wd.hot == i + 1) p.Fill(r, 6 * s, hover);
        MusicGlyph(p, glyph[i], (r.left + r.right) / 2, cy, (i == 1 ? 14 : 12) * s, en[i] ? text : off);
        x += B + G;
    }
    // fio de progresso (ao vivo: cheio)
    D2D1_RECT_F line = D2D1::RectF(6 * s, (float)Ht - 4 * s, (float)Wt - 6 * s, (float)Ht - 2 * s);
    p.Fill(line, 1 * s, ui::Rgba(dk ? 0xFFFFFF : 0x000000, 0.14f));
    float f = pl->duration ? (float)((double)pl->position / pl->duration) : 1.0f;
    if (f > 0) p.Fill(D2D1::RectF(line.left, line.top, line.left + (line.right - line.left) * min(1.0f, f), line.bottom), 1 * s, hi);
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    LONG px = max(tb.left + 4, min(tb.right - (LONG)Wt - 4, wd.ax)), py = tb.top + ((tb.bottom - tb.top) - (LONG)Ht) / 2;
    WidgetPresent(wd, bmp, px, py, Wt, Ht);
    if (pl->playing() && anim) SetTimer(wd.wnd, 3, 40, nullptr); // liga/mantém a animação
    else KillTimer(wd.wnd, 3);
}

// Cartão flutuante: capa, player, título, artista, barra de posição, controles e chips dos players.
static void MusicRender(Widget& wd) {
    media::Snapshot snap = g_music.Get();
    RECT tb{};
    if (wd.docked) { // sem a barra (Explorer reiniciando): mantém o último desenho em vez de virar cartão solto
        if (TaskbarRect(&tb)) MusicRenderDocked(wd, tb, snap);
        return;
    }
    KillTimer(wd.wnd, 3);
    MusicTip(wd, L""); // solto: o cartão já mostra tudo
    const media::Player* pl = MusicPick(snap);
    bool compact = pl && ReadDword(L"MusicCompact", 0); // uma linha: capa, título/artista e os três botões
    const ui::Theme& th = g_theme;
    ClColors c = ClPalette(th);
    float s = GetDpiForWindow(wd.wnd) / 96.0f;
    D2D1_COLOR_F surface = th.classic ? ui::Rgba(0x353A42) : th.neon ? ui::Rgba(0x121215, 0.96f) : th.dark ? ui::Rgba(0x1F1F22, 0.97f) : ui::Rgba(0xFFFFFF, 0.97f);
    D2D1_COLOR_F hi = g_cfg.themeMode == ui::kThemeDark ? th.text : c.accent;
    float M = 14 * s, W = (compact ? 320 : 300) * s;
    bool chips = pl && !compact && snap.players.size() > 1;
    float H = (compact ? 52 : pl ? 12 + 64 + 12 + 18 + 8 + 40 + (chips ? 10 + 26 : 0) + 12 : 76) * s;
    UINT Wt = (UINT)(W + 2 * M), Ht = (UINT)(H + 2 * M);
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, th, tk, s);
    D2D1_RECT_F card = D2D1::RectF(M, M, M + W, M + H);
    float rad = (compact ? 12 : 14) * s;
    p.Shadow(card, rad);
    p.Fill(card, rad, surface);
    p.Stroke(card, rad, c.line, 1 * s);
    float x = card.left + 12 * s, xr = card.right - 12 * s, y = card.top + 12 * s;
    wd.rBtn = wd.rClose = wd.rOpt = wd.rApply = wd.rBack = D2D1::RectF(0, 0, 0, 0);
    wd.rItems.clear();
    if (!pl) {
        ClText(p, T(L"Nada tocando", L"Nothing playing", L"Nada sonando"), D2D1::RectF(x, card.top + 16 * s, xr, card.top + 36 * s), 13.5f, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
        ClText(p, T(L"Abra o Spotify, o YouTube ou outro player", L"Open Spotify, YouTube or another player", L"Abre Spotify, YouTube u otro reproductor"),
               D2D1::RectF(x, card.top + 38 * s, xr, card.top + 58 * s), 12, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    } else if (compact) {
        wd.rItems.assign(5, D2D1::RectF(0, 0, 0, 0));
        float cy = (card.top + card.bottom) / 2, B = 32 * s;
        MusicCover(p, *pl, D2D1::RectF(x - 4 * s, cy - 18 * s, x + 32 * s, cy + 18 * s), 8 * s, c.panel, th.text2);
        bool en[3] = {pl->can.prev, pl->can.toggle || pl->can.play || pl->can.pause, pl->can.next};
        int glyph[3] = {0, pl->playing() ? 2 : 1, 3};
        float bx = xr - 3 * B + 4 * s;
        for (int i = 0; i < 3; ++i) {
            D2D1_RECT_F r = D2D1::RectF(bx + i * B, cy - B / 2, bx + (i + 1) * B, cy + B / 2);
            wd.rItems[i] = en[i] ? r : D2D1::RectF(0, 0, 0, 0);
            if (en[i] && wd.hot == i + 1) p.Fill(r, B / 2, c.hover);
            MusicGlyph(p, glyph[i], (r.left + r.right) / 2, cy, (i == 1 ? 15 : 12) * s, en[i] ? th.text : c.box);
        }
        float tx = x + 42 * s, tr = bx - 6 * s;
        ClText(p, pl->title.empty() ? T(L"Sem título", L"Untitled", L"Sin título") : pl->title, D2D1::RectF(tx, cy - 17 * s, tr, cy + 1 * s), 13, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        ClText(p, pl->artist.empty() ? MusicAppName(pl->app) : pl->artist, D2D1::RectF(tx, cy + 1 * s, tr, cy + 17 * s), 11.5f, th.text2);
        D2D1_RECT_F line = D2D1::RectF(card.left + 10 * s, card.bottom - 3 * s, card.right - 10 * s, card.bottom - 1.5f * s); // fio de progresso
        float f = pl->duration ? (float)((double)pl->position / pl->duration) : 1.0f;
        p.Fill(line, 1 * s, c.track);
        if (f > 0) p.Fill(D2D1::RectF(line.left, line.top, line.left + (line.right - line.left) * min(1.0f, f), line.bottom), 1 * s, pl->playing() ? hi : c.used);
    } else {
        wd.rItems.assign(5, D2D1::RectF(0, 0, 0, 0));
        MusicCover(p, *pl, D2D1::RectF(x, y, x + 64 * s, y + 64 * s), 10 * s, c.panel, th.text2);
        float tx = x + 76 * s;
        p.Fill(D2D1::RectF(tx, y + 8 * s, tx + 6 * s, y + 14 * s), 3 * s, pl->playing() ? hi : c.box);
        ClText(p, MusicAppName(pl->app), D2D1::RectF(tx + 11 * s, y + 3 * s, xr, y + 19 * s), 11, th.text2, DWRITE_FONT_WEIGHT_MEDIUM);
        ClText(p, pl->title.empty() ? T(L"Sem título", L"Untitled", L"Sin título") : pl->title, D2D1::RectF(tx, y + 21 * s, xr, y + 41 * s), 14, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        ClText(p, pl->artist, D2D1::RectF(tx, y + 42 * s, xr, y + 60 * s), 12.5f, th.text2);
        y += 76 * s;
        // barra de posição
        bool canSeek = pl->can.seek && pl->duration > 0;
        std::wstring left = pl->duration ? MusicTime(pl->position) : T(L"AO VIVO", L"LIVE", L"EN VIVO"), right = pl->duration ? MusicTime(pl->duration) : L"";
        float lw = 40 * s;
        ClText(p, left, D2D1::RectF(x, y, x + lw, y + 18 * s), 11, th.text2);
        ClText(p, right, D2D1::RectF(xr - lw, y, xr, y + 18 * s), 11, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
        D2D1_RECT_F track = D2D1::RectF(x + lw + 4 * s, y + 7 * s, xr - lw - 4 * s, y + 11 * s);
        wd.rItems[kMSeek] = canSeek ? D2D1::RectF(track.left, y, track.right, y + 18 * s) : D2D1::RectF(0, 0, 0, 0);
        p.Fill(track, 2 * s, c.track);
        float f = pl->duration ? (float)((double)pl->position / pl->duration) : 1.0f;
        if (f > 0) p.Fill(D2D1::RectF(track.left, track.top, track.left + (track.right - track.left) * min(1.0f, f), track.bottom), 2 * s, canSeek ? th.text : c.used);
        if (canSeek && wd.hot == kMSeek + 1) { float kx = track.left + (track.right - track.left) * min(1.0f, f); p.Fill(D2D1::RectF(kx - 6 * s, y + 3 * s, kx + 6 * s, y + 15 * s), 6 * s, th.text); }
        y += 26 * s;
        // controles
        float cx = (card.left + card.right) / 2, B = 40 * s;
        bool en[3] = {pl->can.prev, pl->can.toggle || pl->can.play || pl->can.pause, pl->can.next};
        int glyph[3] = {0, pl->playing() ? 2 : 1, 3};
        float pos[3] = {cx - 58 * s, cx, cx + 58 * s};
        for (int i = 0; i < 3; ++i) {
            float bb = i == 1 ? 44 * s : 36 * s;
            D2D1_RECT_F r = D2D1::RectF(pos[i] - bb / 2, y + B / 2 - bb / 2, pos[i] + bb / 2, y + B / 2 + bb / 2);
            wd.rItems[i] = en[i] ? r : D2D1::RectF(0, 0, 0, 0);
            if (i == 1) p.Fill(r, bb / 2, wd.hot == 2 ? th.text2 : th.text);
            else if (en[i] && wd.hot == i + 1) p.Fill(r, bb / 2, c.hover);
            D2D1_COLOR_F col = i == 1 ? surface : en[i] ? th.text : c.box;
            if (i == 1) col.a = 1;
            MusicGlyph(p, glyph[i], pos[i], y + B / 2, (i == 1 ? 16 : 14) * s, col);
        }
        y += B;
        if (chips) { // um chip por player
            y += 10 * s;
            float cxp = x;
            for (size_t i = 0; i < snap.players.size() && i < 4; ++i) {
                const media::Player& q = snap.players[i];
                std::wstring n = MusicAppName(q.app);
                float w = ClMeasure(p, n, 11.5f) + 30 * s;
                if (cxp + w > xr) break;
                D2D1_RECT_F r = D2D1::RectF(cxp, y, cxp + w, y + 24 * s);
                bool sel = &q == pl;
                wd.rItems.resize(max(wd.rItems.size(), (size_t)kMChip + i + 1), D2D1::RectF(0, 0, 0, 0));
                wd.rItems[kMChip + i] = r;
                p.Fill(r, 12 * s, sel ? c.hover : wd.hot == (int)(kMChip + i + 1) ? c.hover : c.panel);
                p.Stroke(r, 12 * s, sel ? th.text2 : c.line, 1 * s);
                p.Fill(D2D1::RectF(r.left + 10 * s, r.top + 9 * s, r.left + 16 * s, r.top + 15 * s), 3 * s, q.playing() ? hi : c.box);
                ClText(p, n, D2D1::RectF(r.left + 21 * s, r.top + 4 * s, r.right - 4 * s, r.bottom - 3 * s), 11.5f, sel ? th.text : th.text2);
                cxp += w + 6 * s;
            }
        }
    }
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    LONG px = wd.ax - (LONG)M, py = wd.ay - (LONG)M;
    POINT apt = {wd.ax, wd.ay};
    MONITORINFO mi = {sizeof(mi)}; GetMonitorInfoW(MonitorFromPoint(apt, MONITOR_DEFAULTTONEAREST), &mi);
    if (py + (LONG)Ht > mi.rcWork.bottom) py = max((LONG)mi.rcWork.top, mi.rcWork.bottom - (LONG)Ht);
    if (px + (LONG)Wt > mi.rcWork.right) px = max((LONG)mi.rcWork.left, mi.rcWork.right - (LONG)Wt);
    WidgetPresent(wd, bmp, px, py, Wt, Ht);
}

// Mensagens do mouse do widget de música. Devolve true se tratou (o arrastar, o menu e a posição ficam no WidgetProc).
static bool MusicMouse(HWND h, Widget& wd, UINT msg, LPARAM lp) {
    POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
    auto hitAt = [&]() { for (size_t i = 0; i < wd.rItems.size(); ++i) if (ui::Hit(wd.rItems[i], pt)) return (int)i + 1; return 0; };
    switch (msg) {
    case WM_MOUSEMOVE: {
        if (wd.pressed && !wd.dragging && (abs(pt.x - wd.down.x) > 4 || abs(pt.y - wd.down.y) > 4)) return false; // o WidgetProc arrasta
        int hot = hitAt();
        if (hot != wd.hot) { wd.hot = hot; MusicRender(wd); }
        TRACKMOUSEEVENT te = {sizeof(te), TME_LEAVE, h, 0}; TrackMouseEvent(&te);
        return true;
    }
    case WM_MOUSELEAVE: if (wd.hot) { wd.hot = 0; MusicRender(wd); } return true;
    case WM_SETCURSOR: SetCursor(LoadCursor(nullptr, wd.hot ? IDC_HAND : IDC_ARROW)); return true;
    case WM_LBUTTONUP: {
        bool was = wd.pressed; wd.pressed = false; ReleaseCapture();
        if (!was) return true;
        media::Snapshot snap = g_music.Get();
        const media::Player* pl = MusicPick(snap);
        int hit = hitAt() - 1;
        if (!pl || hit < 0) return true;
        std::wstring app = pl->app;
        if (hit == kMPrev) g_music.Prev(app);
        else if (hit == kMNext) g_music.Next(app);
        else if (hit == kMPlay) { if (pl->can.toggle) g_music.Toggle(app); else if (pl->playing()) g_music.Pause(app); else g_music.Play(app); }
        else if (hit == kMSeek && hit < (int)wd.rItems.size()) {
            const D2D1_RECT_F& r = wd.rItems[kMSeek];
            float f = (pt.x - r.left) / max(1.0f, r.right - r.left);
            g_music.Seek((INT64)(max(0.0f, min(1.0f, f)) * pl->duration), app);
        } else if (hit == kMWho && snap.players.size() > 1) { // troca para o próximo player
            size_t i = 0;
            while (i < snap.players.size() && &snap.players[i] != pl) ++i;
            g_musicSel = snap.players[(i + 1) % snap.players.size()].app;
            MusicRender(wd);
        } else if (hit >= kMChip && (size_t)(hit - kMChip) < snap.players.size()) { g_musicSel = snap.players[hit - kMChip].app; MusicRender(wd); }
        SetTimer(h, 2, 400, nullptr); // redesenha logo que o player responder
        return true;
    }
    }
    return false;
}

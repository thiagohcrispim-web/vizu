// ClaudeUi.inc.h - avisos do Claude Code na ilha, pelos hooks oficiais (Stop e Notification).
// Incluído no Widgets.inc.h, antes da ilha. A edição do settings.json fica em ClaudeHook.h, com teste.
//
// Só com a escolha da pessoa: a página Ilha mostra o trecho exato antes de gravar, e desligar tira só ele.
// Sem chave no registro: ligado quer dizer que os hooks estão no settings.json, apontando para este Vizu.exe.
// Caminho do aviso: Claude Code -> "Vizu.exe /claude-aviso" (JSON na entrada) -> WM_COPYDATA -> ilha.
// Dali saem só o evento e o nome da pasta do projeto: a conversa não é lida, guardada nem enviada.

static std::wstring ClaudeWide(const std::string& s) {
    std::wstring w(MultiByteToWideChar(CP_UTF8, 0, s.data(), (int)s.size(), nullptr, 0), 0);
    if (!w.empty()) MultiByteToWideChar(CP_UTF8, 0, s.data(), (int)s.size(), w.data(), (int)w.size());
    return w;
}
static std::string ClaudeSelf() {
    std::vector<wchar_t> p(32768);
    return vec::Utf8(std::wstring(p.data(), GetModuleFileNameW(nullptr, p.data(), (DWORD)p.size())));
}
static std::wstring ClaudeSettings() { // CLAUDE_CONFIG_DIR muda a pasta .claude de lugar
    std::vector<wchar_t> d(32768);
    const DWORD n = GetEnvironmentVariableW(L"CLAUDE_CONFIG_DIR", d.data(), (DWORD)d.size());
    if (n && n < d.size()) return std::wstring(d.data(), n) + L"\\settings.json";
    const std::wstring home = AiHome();
    return home.empty() ? L"" : home + L"\\.claude\\settings.json";
}
// false: existe, mas não deu para ler. Nunca confundir com vazio: gravaria por cima dos ajustes da pessoa.
static bool ClaudeLoad(const std::wstring& path, std::string* text) {
    text->clear();
    HANDLE h = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (h == INVALID_HANDLE_VALUE) { const DWORD e = GetLastError(); return !path.empty() && (e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND); }
    LARGE_INTEGER sz{};
    bool ok = GetFileSizeEx(h, &sz) && sz.QuadPart <= 4 << 20;
    if (ok) {
        DWORD got = 0;
        text->resize((size_t)sz.QuadPart);
        ok = text->empty() || (ReadFile(h, text->data(), (DWORD)text->size(), &got, nullptr) && got == text->size());
    }
    CloseHandle(h);
    return ok;
}
static bool ClaudeSave(std::wstring path, const std::string& text) { // grava ao lado e troca no fim
    HANDLE cur = CreateFileW(path.c_str(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (cur != INVALID_HANDLE_VALUE) { // settings.json pode ser um atalho para outra pasta: troca o arquivo de verdade
        std::vector<wchar_t> p(32768);
        const DWORD n = GetFinalPathNameByHandleW(cur, p.data(), (DWORD)p.size(), FILE_NAME_NORMALIZED);
        CloseHandle(cur);
        if (n && n < p.size()) path.assign(p.data(), n);
    } else CreateDirectoryW(path.substr(0, path.find_last_of(L'\\')).c_str(), nullptr);
    const std::wstring tmp = path + L".vizu-tmp";
    HANDLE h = CreateFileW(tmp.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    DWORD put = 0;
    bool ok = WriteFile(h, text.data(), (DWORD)text.size(), &put, nullptr) && put == text.size() && FlushFileBuffers(h);
    CloseHandle(h);
    ok = ok && MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING);
    if (!ok) DeleteFileW(tmp.c_str());
    return ok;
}

static struct { std::string before, after, shown; ULONGLONG at = 0; bool on = false; } g_clh; // o que foi mostrado; e se está ligado, conferido a cada 2 s
static bool ClaudeOn() {
    if (!g_clh.at || GetTickCount64() - g_clh.at > 2000) {
        std::string t;
        g_clh.on = ClaudeLoad(ClaudeSettings(), &t) && claude::Has(t, ClaudeSelf());
        g_clh.at = GetTickCount64();
    }
    return g_clh.on;
}
static bool ClaudePlan() { // prepara o que será mostrado; ainda não grava nada
    if (!ClaudeLoad(ClaudeSettings(), &g_clh.before)) return false;
    g_clh.after = g_clh.before;
    return claude::Add(g_clh.after, ClaudeSelf(), &g_clh.shown);
}
enum { kClOk, kClChanged, kClFailed };
static int ClaudeApply() { // grava exatamente o que foi mostrado
    std::string now;
    g_clh.at = 0;
    if (!ClaudeLoad(ClaudeSettings(), &now)) return kClFailed;
    if (now != g_clh.before) return kClChanged; // mudou enquanto a pessoa lia
    return ClaudeSave(ClaudeSettings(), g_clh.after) ? kClOk : kClFailed;
}
static bool ClaudeUndo() { // desligar, redefinir e desinstalar: tira só o trecho do Vizu
    std::string t;
    g_clh.at = 0;
    if (!ClaudeLoad(ClaudeSettings(), &t)) return false;
    const std::string was = t;
    if (!claude::Remove(t)) return was.find(claude::kMark) == std::string::npos;
    return t == was || ClaudeSave(ClaudeSettings(), t);
}

// ---------- o aviso ----------
constexpr ULONG_PTR kClaudeCopy = 0x565A434C;
// "Vizu.exe /claude-aviso": não abre janela, não escreve na saída (o Claude leria) e nunca devolve erro.
static int ClaudeHookRun() {
    std::string in;
    HANDLE h = GetStdHandle(STD_INPUT_HANDLE);
    char b[16384]; DWORD got = 0;
    while (h && h != INVALID_HANDLE_VALUE && in.size() < 32u << 20 && ReadFile(h, b, sizeof(b), &got, nullptr) && got) in.append(b, got);
    const claude::Notice n = claude::Read(in);
    HWND w = n.what ? FindWindowW(L"VizuWnd", nullptr) : nullptr; // com o Vizu fechado, não faz nada
    if (!w) return 0;
    const std::wstring msg = wchar_t(n.what) + ClaudeWide(n.where).substr(0, 64);
    COPYDATASTRUCT c = {kClaudeCopy, (DWORD)(msg.size() * sizeof(wchar_t)), (void*)msg.data()};
    DWORD_PTR r = 0;
    SendMessageTimeoutW(w, WM_COPYDATA, 0, (LPARAM)&c, SMTO_ABORTIFHUNG, 2000, &r);
    return 0;
}

static struct { bool needs = false; std::wstring where; ULONGLONG until = 0; } g_cln; // o aviso na tela
static void IslandAlert(int ms); // Island.inc.h
static bool ClaudeNotice() { return g_cln.until > GetTickCount64(); }
static void ClaudeArrived(const COPYDATASTRUCT* c) { // qualquer programa pode mandar: confere tudo e só mostra texto
    if (c->dwData != kClaudeCopy || !c->lpData || c->cbData < sizeof(wchar_t) || c->cbData > 65 * sizeof(wchar_t) || !ClaudeOn()) return;
    std::wstring m((const wchar_t*)c->lpData, c->cbData / sizeof(wchar_t));
    if (m[0] != L'S' && m[0] != L'N') return;
    g_cln.needs = m[0] == L'N';
    g_cln.where = m.substr(1);
    for (wchar_t& x : g_cln.where) if (x < 32) x = L' ';
    const int ms = g_cln.needs ? 60000 : 12000;
    g_cln.until = GetTickCount64() + ms;
    IslandAlert(ms);
}

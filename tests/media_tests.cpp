// Motor do widget de música (Media.inc.h): sem player aberto, ou sem a API de mídia do Windows (Wine),
// precisa devolver vazio sem travar e sem derrubar o programa.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include "../Media.inc.h"
#include <iostream>
#include <stdexcept>

static int checks = 0;
static void Check(bool ok, const char* message) { ++checks; if (!ok) throw std::runtime_error(message); }

int wmain() {
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    try {
        // Leitura direta sem gerenciador: vazio.
        media::Snapshot s = media::Poll(nullptr);
        Check(s.empty() && s.current == -1 && !s.now(), "Poll(nullptr) precisa devolver vazio");
        Check(!media::Send(nullptr, L"", media::kToggle), "comando sem gerenciador não pode dar certo");

        // Gerenciador real: no Wine/CI não existe (nullptr); num PC sem player devolve lista vazia.
        DWORD t0 = GetTickCount();
        media::ISessionManager* mgr = media::RequestManager();
        s = media::Poll(mgr);
        if (mgr) mgr->Release();
        Check(GetTickCount() - t0 < 3 * media::kTimeout, "pedir o gerenciador passou do tempo-limite");
        std::wcout << L"players encontrados: " << s.players.size() << L"\n";
        if (s.now()) Check(s.now()->duration >= 0 && s.now()->position >= 0, "posição/duração negativas");

        // Motor completo: liga, recebe comandos, desliga rápido.
        media::Engine e;
        e.Start();
        e.Toggle(); e.Next(); e.Prev(); e.Seek(0); e.Play(L"nao.existe"); e.Pause();
        Sleep(1500);
        media::Snapshot g = e.Get();
        Check(g.players.size() == s.players.size() || !g.empty(), "retrato inconsistente");
        t0 = GetTickCount();
        e.Stop();
        Check(GetTickCount() - t0 < 3 * media::kTimeout, "Stop demorou demais");
        Check(e.Get().empty(), "depois de Stop o retrato precisa ficar vazio");
        e.Start(); e.Stop(); // religar e desligar de novo
    } catch (const std::exception& ex) {
        std::cerr << "FALHOU: " << ex.what() << "\n";
        return 1;
    }
    std::cout << "media_tests: " << checks << " verificações ok\n";
    return 0;
}

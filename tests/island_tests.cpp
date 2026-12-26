// Prioridade das atividades ao vivo da ilha e o ponto da borda onde ela fica ao ser solta.
#include "../IslandLive.h"
#include <cstdio>
#include <initializer_list>

using namespace isle;
static int bad = 0, checks = 0;
static void Check(Kind got, Kind want, const char* what) { ++checks; if (got != want) { ++bad; std::printf("FALHOU %s: %d em vez de %d\n", what, got, want); } }
static void At(Place got, int edge, int pos, const char* what) { ++checks; if (got.edge != edge || got.pos != pos) { ++bad; std::printf("FALHOU %s: borda %d pos %d\n", what, got.edge, got.pos); } }

int main() {
    Activity a;
    Check(Pick(a), kIsClock, "nada acontecendo: relógio");
    a.event = 60; Check(Pick(a), kIsEvent, "compromisso na próxima hora");
    a.music = true; Check(Pick(a), kIsMusic, "música vence compromisso distante");
    a.event = 16; Check(Pick(a), kIsMusic, "16 minutos ainda é distante");
    a.event = 15; Check(Pick(a), kIsEvent, "15 minutos vence a música");
    a.event = 0; Check(Pick(a), kIsEvent, "começando agora");
    a.focus = true; Check(Pick(a), kIsFocus, "foco vence compromisso");
    a.conv = true; Check(Pick(a), kIsJob, "conversão vence foco");
    a.rec = true; Check(Pick(a), kIsRec, "gravação vence tudo");
    a = {}; a.rec = true; Check(Pick(a), kIsRec, "só gravação");
    a = {}; a.music = true; Check(Pick(a), kIsMusic, "só música");
    At(Snap(1920, 1040, 960, 5, 24), kTop, 500, "meio do topo");
    At(Snap(1920, 1040, 980, 5, 24), kTop, 500, "quase no meio: encaixa");
    At(Snap(1920, 1040, 480, 5, 24), kTop, 250, "um quarto do topo");
    At(Snap(1920, 1040, 1440, 1030, 24), kBottom, 750, "base");
    At(Snap(1920, 1040, 10, 260, 24), kLeft, 250, "esquerda");
    At(Snap(1920, 1040, 1915, 780, 24), kRight, 750, "direita");
    At(Snap(1920, 1040, 2500, 1500, 24), kRight, 1000, "fora da tela, no canto");
    At(Snap(1920, 1040, -300, -5, 24), kLeft, 0, "fora da tela, canto de cima");
    At(Snap(0, 0, 0, 0, 24), kTop, 500, "monitor sem tamanho");
    const float W = 600, H = 166;
    for (int f : {1, 4}) for (int i = 0; i <= f; ++i) {
        const Tile t = DropTile(i, f, W);
        ++checks; if (DropAt((t.l + t.r) / 2, H / 2, W, H, f) != i || t.r - t.l < 60) { ++bad; std::printf("FALHOU alvo %d de %d\n", i, f); }
        ++checks; if (i < f ? t.r >= DropTile(i + 1, f, W).l : t.r > W - kTilePad + 0.01f) { ++bad; std::printf("FALHOU alvo %d de %d invade o vizinho\n", i, f); }
    }
    for (float y : {2.0f, H - 2}) { ++checks; if (DropAt(400, y, W, H, 4)) { ++bad; std::printf("FALHOU beirada converteu\n"); } }
    ++checks; if (DropAt(400, H / 2, W, H, 0)) { ++bad; std::printf("FALHOU converteu o que não converte\n"); }
    std::printf("ilha: %d verificações, %d falhas\n", checks, bad);
    return bad != 0;
}

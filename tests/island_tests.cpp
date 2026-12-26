// Prioridade das atividades ao vivo da ilha.
#include "../IslandLive.h"
#include <cstdio>

using namespace isle;
static int bad = 0, checks = 0;
static void Check(Kind got, Kind want, const char* what) { ++checks; if (got != want) { ++bad; std::printf("FALHOU %s: %d em vez de %d\n", what, got, want); } }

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
    std::printf("ilha: %d verificações, %d falhas\n", checks, bad);
    return bad != 0;
}

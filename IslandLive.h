// IslandLive.h - o que a ilha fechada mostra quando há mais de uma atividade. Sem Windows: testado em tests/island_tests.cpp.
#pragma once

namespace isle {
enum Kind { kIsNone, kIsClock, kIsFocus, kIsEvent, kIsMusic, kIsRec, kIsJob };

struct Activity {
    bool rec = false;     // gravando ou salvando o vídeo
    bool conv = false;    // conversão em andamento
    bool focus = false;   // Foco ou pausa contando
    long long event = -1; // minutos até o próximo compromisso da próxima hora; -1: nenhum
    bool music = false;   // tocando, ou pausada há menos de 1 minuto
};

// Primeiro o que a pessoa não pode esquecer ligado, depois o que tem hora, por último o que é só companhia.
inline Kind Pick(const Activity& a) {
    if (a.rec) return kIsRec;
    if (a.conv) return kIsJob;
    if (a.focus) return kIsFocus;
    if (a.event >= 0 && a.event <= 15) return kIsEvent;
    if (a.music) return kIsMusic;
    if (a.event >= 0) return kIsEvent;
    return kIsClock;
}
}

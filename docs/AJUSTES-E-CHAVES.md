# Ajustes e chaves do registro

Cada ajuste das Configurações, a chave em que ele fica guardado e o controle que o muda.
Todas as chaves ficam em `HKCU\Software\DesignThumbs`, menos "Abrir com o Windows".
Nos seletores com várias opções, a coluna Controle mostra só a primeira.

O pré-teste (`.github/scripts/precheck.py`) lê este arquivo e barra o envio se um controle sumir da tela,
se uma chave deixar de ser lida ou gravada, ou se aparecer uma chave que não está aqui.
**Não renomeie chaves**: quem já usa o Vizu perderia o ajuste.

## Ajustes

| Página | Ajuste | Chave | Controle |
| --- | --- | --- | --- |
| Barra do topo | Estilo de uso | `SettingsPreset` | `kPreset0` |
| Geral | Abrir com o Windows | (tarefa de início do Windows) | `kTogAuto` |
| Geral | Tema | `Theme2` | `kTheme0` `kTheme4` |
| Geral | Cor de destaque (Crispy) | `NeonColor` | `kNeon0` `kNeonRgb` |
| Geral | Velocidade da animação | `AnimSpeed` | `kAnim0` |
| Geral | Fonte do programa | `UiFont` | `kUiFont` |
| Geral | Ícone na bandeja | `TrayIcon` | `kTogTray` |
| Geral | Idioma | `Language` | `kLangPt` |
| Geral | Atualizações automáticas | `AutoUpdate` | `kTogUpdate` |
| Geral | Enviar relatórios | `SendReports` | `kTogReports` |
| Visualizar | Visualizar com a barra de espaço | `SpacePreview` | `kTogSpace` |
| Visualizar | Conta-gotas | `ColorPicker` | `kTogPicker` |
| Converter | Pressione ALT para converter | `AltButtons` | `kTogAlt` |
| Converter | Tempo segurando o ALT | `AltDelay` | `kDelayMinus` |
| Converter | Resolução | `ConvertDpi` | `kDpi72` |
| Converter | PDF compactado ou sem compressão | `PdfUncompressed` | `kPdfSmall` |
| Converter | Texto dos vetores em curvas | `VectorTextPaths` | `kVecText` |
| Converter | Qualidade do JPG | `JpgQuality` | `kQualMinus` |
| Converter | Qualidade do WebP | `WebpQuality` | `kWebpMinus` |
| Relógio e Agenda | Relógio | `ClockOn` | `kClockOn` |
| Relógio e Agenda | Agenda | `ClockAgenda` | `kAgendaOn` |
| Relógio e Agenda | Tamanho do relógio | `ClockScale` | `kClk100` |
| Relógio e Agenda | Fonte do relógio | `ClockFont` `ClockSize` | `kClockFont` |
| Relógio e Agenda | Fixar na barra de tarefas | `ClockDocked` | `kClockDock` |
| Relógio e Agenda | Antifurto | `ClockTheft` | `kTheftOn` |
| Relógio e Agenda | Pomodoro | `ClockPomo` | `kFocoOn` |
| Relógio e Agenda | Tempos do Pomodoro | `PomoTimes` | `kPomoT0` |
| Relógio e Agenda | Cores do Pomodoro | `PomoColors` | `kPomoC0` |
| Ilha | Ilha | `Island` | `kTogIsle` |
| Ilha | Formato da ilha | `IslandForm` | `kIsleForm0` |
| Ilha | Como a ilha abre | `IslandOpen` | `kIsleOpen0` |
| Ilha | Monitores da ilha | `IslandMonitors` | `kIsleMon0` |
| Ilha | Velocidade da ilha | `IslandSpeed` | `kIsleSpeed0` |
| Ilha | Abas da ilha | `IslandTabs` | `kIsleTab0` |
| Ilha | Blocos do Início | `IslandBlocks` | `kIsleBlk0` |
| Ilha | Posição da ilha (arrastar grava as duas) | `IslandEdge` `IslandPos` | `kIsleEdge0` |
| Ilha | Ocultar sozinha | `IslandHide` | `kTogIsleHide` |
| Ilha | Avisos do Claude Code | (hooks no `settings.json` do Claude Code) | `kTogIsleClaude` |
| Ilha | Tamanho da ilha | `IslandSize` | `kIsleSizeMinus` |
| Ilha | Atividades ao vivo | `IslandLive` | `kTogIsleLive` |
| Ilha | Receber arquivos | `IslandDrop` | `kTogIsleDrop` |
| Widgets | Disco | `DiskWidget` | `kTogDiskW` |
| Widgets | Avisar pouco espaço | `DiskWarn` | `kTogDiskWarn` |
| Widgets | Limite do aviso | `DiskLimit` | `kDiskLimMinus` |
| Widgets | Discos mostrados | `DiskAll` | `kDiskAll0` |
| Widgets | Desempenho | `PerfWidget` | `kTogPerfW` |
| Widgets | Bateria | `BatWidget` | `kTogBatW` |
| Widgets | Bateria na barra de tarefas | `BatDocked` | `kTogBatDock` |
| Widgets | Música | `MusicWidget` | `kTogMusicW` |
| Widgets | Música na barra de tarefas | `MusicDocked` | `kTogMusicDock` |
| Widgets | Música compacta | `MusicCompact` | `kTogMusicCompact` |
| Widgets | Limites de IA | `AiWidget` | `kTogAiW` |
| Widgets | IA: borda da tela | `AiEdge` | `kAiEdge0` |
| Widgets | IA: o que mostrar | `AiShow` | `kAiShow0` |
| Widgets | IA: mostrar o que resta | `AiShowLeft` | `kAiShowLeft` |
| Widgets | IA: limite de atenção | `AiWarn` | `kAiWarnMinus` |
| Widgets | IA: limite crítico | `AiCrit` | `kAiCritMinus` |
| Widgets | IA: tamanho | `AiSize` | `kAiSize0` |
| Widgets | IA: anel da semana | `AiWeekRing` | `kAiWeek0` |
| Widgets | IA: esconder em tela cheia | `AiHideFull` | `kAiHideFull` |
| Widgets | IA: avisar quando renovar | `AiResetNotify` | `kAiNotify` |
| Widgets | IA: som do aviso | `AiResetSound` | `kAiSound` |
| Ferramentas | Botão da Limpeza | `ClockClean` | `kTogClockClean` |
| Ferramentas | Apagar temporários de vez | `TempPermanent` | `kTogTempDel` |
| Ferramentas | Idade dos temporários | `CleanAgeDays` | `kAge1` |
| Ferramentas | Limpar a Lixeira | `CleanRecycle` | `kTogCleanBin` |
| Ferramentas | Copiar texto da tela | `OcrOn` | `kOcrOn` |
| Ferramentas | Botão de copiar texto | `ClockOcr` | `kTogOcrBtn` |
| Ferramentas | Juntar linhas do texto | `OcrJoin` | `kOcrKeep` |
| Ferramentas | Botão de gravar | `ClockRec` | `kTogRecBtn` |
| Ferramentas | Botão do chat | `ClockChat` | `kTogChat` |
| Ferramentas | Programa ou site do chat | `ClockApp` | `kChatEdit` |
| Ferramentas | Histórico da área de transferência | `ClipOn` | `kTogClip` |
| Ferramentas | Programas ignorados no histórico | `ClipIgnore` | `kClipApps` |
| Wall Engine | Chuva digital ou Olho | `RainEnabled` `EyeOn` | `kLive0` |
| Wall Engine | Cor da chuva | `RainColor` | `kRainColor0` `kRainColorCustom` |
| Wall Engine | Opacidade da chuva | `RainOpacity` | `kRainOpacityMinus` |
| Wall Engine | Duração do ciclo | `RainCycleMs` | `kRainCycleMinus` |
| Wall Engine | Proporção da ponta | `RainHeadRatio` | `kRainHeadMinus` |
| Wall Engine | Caracteres | `RainCharset` | `kRainChar0` |
| Wall Engine | Caracteres próprios | `RainCustomChars` | `kRainCustomChars` |
| Wall Engine | Quadros por segundo | `RainFps` | `kRainFps0` |
| Wall Engine | Grade do Olho | `EyeGrid` | `kEyeGrid0` |
| Wall Engine | Tamanho do Olho | `EyeSize` | `kEyeSizeMinus` |
| Wall Engine | WallClock | `WallClock` | `kWcOn` |
| Wall Engine | WallClock: fonte | `WallClockFont` `WallClockFontWeight` `WallClockFontItalic` | `kWcFont` |
| Wall Engine | WallClock: cores | `WallClockColor1` `WallClockColor2` `WallClockColor3` | `kWcCol0` |
| Wall Engine | WallClock: quantas cores | `WallClockColors` | `kWcColMinus` `kWcColPlus` |
| Wall Engine | WallClock: opacidade | `WallClockOpacity` | `kWcOpMinus` |
| Wall Engine | WallClock: tamanho | `WallClockSize` | `kWcSizeMinus` |
| Wall Engine | WallClock: vidro | `WallClockGlass` | `kWcGlass` |
| Wall Engine | Calendário | `WallCalendar` | `kCalOn` |
| Wall Engine | Calendário: fundo | `WallCalBox` | `kCalBox` |
| Wall Engine | Calendário: opacidade | `WallCalOpacity` | `kCalOpMinus` |
| Wall Engine | Calendário: números | `WallCalNumbers` | `kCalNum` |
| Teclado | Atalho de copiar texto | `OcrHotkey` | `kHkOcr` |
| Teclado | Atalho da Limpeza | `CleanHotkey` | `kHkClean` |
| Teclado | Atalho de gravar | `RecHotkey` | `kHkRec` |
| Teclado | Atalho da Agenda | `AgendaHotkey` | `kHkAgenda` |
| Teclado | Atalho do Foco | `FocusHotkey` | `kHkFocus` |
| Teclado | Atalho de tocar ou pausar | `PlayHotkey` | `kHkPlay` |
| Teclado | Atalho da área de transferência | `ClipHotkey` | `kHkClip` |
| Teclado | Atalho das Configurações | `SettingsHotkey` | `kHkSettings` |

O link do **Google Agenda** não fica no registro: vale como senha e é guardado cifrado em
`%LOCALAPPDATA%\DesignThumbs\google-agenda\link.dat` (a última cópia fica ao lado, em `copia.dat`).

## Mudam fora das Configurações

Arrastando um widget, redimensionando a janela ou na barra de gravação.

- Janela: `SettingsW` `SettingsH`
- Relógio: `ClockX` `ClockY` `DockX`
- Widgets: `DiskWidgetX` `DiskWidgetY` `PerfWidgetX` `PerfWidgetY` `PerfDocked` `PerfDockX` `BatWidgetX` `BatWidgetY` `BatDockX` `MusicWidgetX` `MusicWidgetY` `MusicDockX`
- IA: `AiPos` `AiMonX` `AiMonY`
- Calendário: `WallCalX` `WallCalY` `WallCalScale`
- Gravação: `RecHide` `RecMic` `RecSystemAudio`

## Ficam ao redefinir

"Redefinir ajustes" apaga tudo o que está acima, menos `Language` e `SendReports`, e não toca nestas chaves
nem nos arquivos da agenda, do Google Agenda, da ilha e da área de transferência. "Abrir com o Windows" segue o estilo Designer, aplicado em seguida.

- Escolhas da pessoa: `Language` `SendReports`
- Instalação: `Edition` `VectorConverterInstalled` `TutorialRev` `LastUpdateCheck` `Theme`
- Relatórios: `ReportId` `ReportDay_` `SelfTest`
- Dados: `GameBest` `CleanLastFound` `RingApp`
- Relógio do Windows escondido pelo Vizu: `TrayClockHidden`

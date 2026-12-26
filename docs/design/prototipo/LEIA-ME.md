# Protótipo da interface do Vizu (9.13)

Arquivos de referência das telas aprovadas e dos temas. Não são carregados pelo programa.

- `canvas.json`: índice do canvas (posição, tamanho e título de cada tela).
- `*.dc.html`: uma tela por arquivo.
  - `Config*.dc.html`: Configurações da 9.12 (veja a seção abaixo).
  - `Settings-copia.dc.html`, `Settings-Lite-copia.dc.html`: Configurações até a 9.11, guardadas como registro.
  - `V-*`: tema Vizu Classic. `L-*`: tema Claro. `D-*`: tema Escuro. `CrispyV2-*`: tema Vizu Crispy (visual V2, 9.13; substitui o antigo `C-Settings`). `W-*`: Padrão Windows.
  - `Inst-*-copia`: telas aprovadas do instalador.
  - `Ring`, `Toast`, `Preview`, `Clock`, `Ocr`, `Agenda`, `Extras`, `Picker`: telas de uso e ferramentas.

O `canvas.json` é o índice exportado pela ferramenta de design e lista mais telas do que há aqui. Não estão nesta pasta: as variações de tema (`L-`, `D-`, `W-`, `C-`) de Ring, Preview, Toast, Clock, Ocr e Agenda; `V-Agenda`, `V-Clock`, `V-Ocr`, `V-Toast`, `V-Extras` e `Main`. `V-Settings` era idêntico a `Settings-copia`, e `Settings-Lite` a `Settings-Lite-copia`; ficou só uma cópia de cada.

## Limpeza (9.9)

Janela Limpeza (antigo CrispyClean). Plano em `../limpeza-plano.md`.

- `Limpeza-A`, `Limpeza-B`, `Limpeza-C`: três composições do resumo. **Escolhida: B (faixa no topo).** A e C ficam como registro.
- `Limpeza-B1` a `B8`: Analisando, Resultado, Mapa, Confirmar, Fechar programas, Limpando, Relatório e a seção nas Configurações, em Vizu Classic e Claro.
- `Limpeza-B9`: widget de disco nos 5 temas (normal, pouco espaço, aberto).
- `Limpeza-B10`: resultado nos 5 temas e a janela na largura mínima (560 px).
- `Limpeza-B11`: widget de desempenho nos 5 temas (leve, lento, aberto com o que está pesando).

## Configurações com presets (9.12)

Página "2 · Vizu Classic" do canvas. O programa segue estas telas (`PaintSettings` em `Vizu.cpp`).

- `Config.dc.html`: preset **Design** (padrão), com todos os "Avançado" fechados.
- `Config-Minimal.dc.html`: preset **Minimal**: só Ver com a barra de espaço e OCR ligados.
- `Config-Custom.dc.html`: **Custom**, que entra sozinho quando uma opção muda depois de aplicar Minimal ou Design.
- `Config-Avancado.dc.html`: os quadros de "Avançado" abertos.
- `Config-Lite.dc.html`: edição Lite, sem presets, com Ver, Outros (OCR) e Sistema.

Chaves de registro novas em `HKCU\Software\DesignThumbs`: `SettingsPreset` (0 Minimal, 1 Design, 2 Custom; 100 = aplicar Design na primeira abertura depois de uma instalação nova), `ClockOcr` (botão do OCR no relógio), `ClockChat` (botão do ChatGPT no relógio, 9.12.1; o endereço continua em `ClockApp`), `OcrHotkey` e `CleanHotkey` (modificadores << 16 | tecla virtual; o OCR usa Ctrl+Alt+T por padrão e a Limpeza começa sem atalho).

## Vizu Crispy V2 (9.13)

Página "5.2 · Crispy V2" do canvas, 21 telas. O tema continua se chamando **Vizu Crispy**; só o visual mudou.

- `CrispyV2-Config*.dc.html`: Configurações (Design, Minimal, Custom, Avançado aberto e Lite).
- `CrispyV2-Usar-*`: Espiar, Converter, Aviso e bandeja, Conta-gotas.
- `CrispyV2-Ferr-*`: Relógio e Foco, Ler texto, Agenda, Extras.
- `CrispyV2-Limpeza-B1` a `B8`: a janela Limpeza do analisando às Configurações.

Tokens (em `ui::CrispyTheme` e `ui::Painter::Card` no `Ui.h`): fundo #08080A, cor dominante #FF6633 ("Cor do neon"), base dos cartões #16171B com degradê de 115° (rgba(10,11,14,.94) → rgba(18,19,24,.94) 45% → rgba(22,23,27,.92) 75% → rgba(30,32,40,.90)), borda de 1 px em degradê (branco 10% → laranja 18% em 35% → laranja 55% em 70% → #FF8A5C), filete branco de 6% no topo, divisórias #232326, texto secundário #A8A8AF.

Como o Direct2D reproduz o que é CSS no protótipo:

- `backdrop-filter`: acrílico do DWM (`DWMWA_SYSTEMBACKDROP_TYPE`) com grafite a 55% por cima; sem ele, #08080A com as manchas laranja e azulada (`ui::Backdrop`). Com o acrílico, os cantos são os do Windows 11.
- Neon (`box-shadow` em duas camadas): camadas concêntricas translúcidas (`Painter::Neon`), só nos controles que usam a cor dominante.
- Desde a 9.13.1 o app não desenha o brilho atrás dos cartões nem o granulado das telas: a separação vem do degradê e da borda.
- Luz que segue o cursor: pincel radial na posição do mouse, no preenchimento e na borda (`Painter::CursorLight`).
- `transition`: `ui::Anim`, com valores que deslizam até o alvo (ease-out cubic-bezier(0.23, 1, 0.32, 1) nas entradas, ease-in-out no que já está na tela). Só roda enquanto algo anima e nunca com a janela oculta ou minimizada. Com "Mostrar animações no Windows" desligado, sobram só fades de até 150 ms.

## Configurações novas e ilha no topo (aprovado em 23/12/2026)

`Configuracoes-e-Ilha.html`: protótipo navegável em um arquivo só, sem internet (a fonte Inter vai embutida). O programa segue esta tela: as Configurações em `Vizu.cpp` e a ilha em `Island.inc.h`, `IslandOpen.inc.h` e `IslandFiles.inc.h`.

- **Páginas completas:** Geral, Widgets e Teclado. As outras cinco mostram só os nomes dos ajustes, iguais aos da v20.
- **Mudou depois do protótipo (24/12/2026):** Widgets virou "Seus widgets" (miniaturas dos ligados), ajustes do escolhido, "Adicionar widgets" (os desligados) e a ilha no fim. Teclado tem uma linha de 60 px por ação, com ícone, nome, descrição, tecla e restaurar. Nas duas páginas vale o programa.
- **Ilha:** fechada, com atividade ao vivo (música, foco, compromisso), as 5 abas abertas e recebendo um arquivo, nos formatos Notch e Pílula. Os ajustes dela ficam em Widgets, no grupo "Ilha no topo".
- **Mudou na ilha depois do protótipo (dezembro de 2026):** as abas ficam numa pílula separada, 8 px abaixo da ilha, e cada aba tem a sua largura (520 a 640 px). A ilha pode ficar em qualquer ponto das quatro bordas (arrastando ou em Posição); na base, as abas ficam em cima dela. Ocultar sozinha vale para os dois formatos e já vem ligado na Pílula. Abrir ao passar o cursor é o padrão. Há uma ilha por monitor escolhido. A ilha nunca recebe o foco do teclado. Os ajustes da ilha saíram de Widgets e têm página própria, Ilha. O Início mostra até 3 blocos escolhidos (440, 560 ou 760 px de largura), e a linha de disco, desempenho e bateria virou o bloco Estado do PC. A atividade ao vivo ganhou gravação e conversão, e a ordem quando há mais de uma é: gravação, conversão, foco, compromisso em até 15 min, música, compromisso na próxima hora (`IslandLive.h`). Nesses pontos vale o programa.
- **Barra tracejada embaixo:** controles do protótipo, não faz parte do Vizu. Troca tema, formato e estado da ilha, mostra o conteúdo vazio, as animações reduzidas e a tabela "Todos os estados" (normal, com o cursor, foco e desativado).
- **Mudou depois do protótipo:** ao arrastar um arquivo, em vez de Guardar e Converter, a ilha mostra Guardar e um alvo por formato (PNG, JPG, PDF, WEBP); Word, Excel e PowerPoint só têm PDF.
- **Avisos do Claude Code** (depois do protótipo): "Claude terminou" por 12 s e "Claude precisa de você" por até 1 minuto, com o nome da pasta. Passam na frente das atividades ao vivo; abrir a ilha dispensa.
- **Link direto:** o endereço guarda o estado, por exemplo `#pagina=widgets&tema=crispy&formato=pilula&ilha=agenda`. Em `ilha`: `fechada`, `vivo-musica`, `vivo-foco`, `vivo-agenda`, `inicio`, `musica`, `agenda`, `arquivos`, `ia`, `recebendo`. `vazio=1` e `reduz=1` ligam os outros dois.

Medidas: linha 48 px, item do menu 38 px, título 24 px, ícone do título 56 px, menu 232 px (64 px recolhido, sozinho abaixo de 720 px), janela mínima 600 × 500. Ilha: 184 × 34 fechada, 272 × 34 ao vivo, 640 de largura aberta, 440 × 166 recebendo.

Movimento: abrir 480 ms `cubic-bezier(.3,1.25,.4,1)`; fechar 300 ms `cubic-bezier(.23,1,.32,1)`; troca de aba com saída de 160 ms e entrada de 360 ms, 28 px na direção da aba. Com animações reduzidas, só esmaecer em até 150 ms.

Cores: os temas saem de `Ui.h`. O laranja só preenche; o texto por cima é preto.

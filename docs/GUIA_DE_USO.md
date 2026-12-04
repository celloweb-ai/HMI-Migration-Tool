# Guia de Uso — HMI Migration Tool

Aplicativo desktop 100% offline para extrair, recortar, limpar, ampliar e exportar fundos de displays industriais em **JPG** e **PNG** para o PI Vision a partir de arquivos PDF, DOCX e imagens raster.

---

## Visão geral do fluxo

O aplicativo é organizado em **4 etapas sequenciais** na barra superior:

1. **Selecionar telas** — Importação de arquivos e escolha exata das páginas/telas.
2. **Delimitar display** — Recorte preciso da área de processo (automático e manual) e seleção de valores numéricos.
3. **Configurar, filtros e revisar (QA Review)** — Presets rápidos, OCR duplo, limpeza Experion → PI Vision, filtros automáticos e manuais em prévia de alta definição (até 4096 px na origem) com validação QA Gate e comparação visual.
4. **Exportar ZIP** — Escolha de resolução (`3072×1806` PI Vision padrão, Full HD, 2K, `3702×1940` Experion, 4K ou 8K), formato (**JPG compacto**, **PNG sem perdas** ou **JPG + PNG sem perdas**) e geração do pacote `.zip` com registro no `manifest.json`.

Pressione **`F1`** (ou clique em **Ajuda** no topo) a qualquer momento para abrir o resumo interativo dentro do aplicativo.

---

## Etapa 1 — Selecionar telas

1. **Importar documentos**
   - Arraste arquivos **PDF**, **DOCX**, **PNG**, **JPG**, **BMP** ou **TIFF** para qualquer área da janela, ou clique em **+ Adicionar arquivos** (`Ctrl+O`).
   - Você também pode abrir uma sessão salva (`.pivision`) via **Abrir sessão** ou testar o fluxo com **Abrir demonstração**.
2. **Seleção inicial em `Nenhuma` (NONE)**
   - Ao importar um PDF com dezenas ou centenas de páginas, **nenhuma página vem marcada por padrão** (`0 selecionadas`). Isso evita processamento acidental de páginas de capa, índice ou anexos.
3. **Marcar as telas desejadas**
   - Digite o intervalo no campo **Intervalo** (ex.: `1, 3-5, 12`), clique nos checkboxes individuais ou use **Todas** / **Nenhuma**.
   - Use o filtro por nome/página para localizar rapidamente telas em documentos grandes.
   - **Atalho rápido:** dê **duplo clique** na miniatura de uma tela para marcá-la automaticamente e avançar direto para a **Etapa 2**.

---

## Etapa 2 — Delimitar display (Recorte de alta precisão)

O objetivo desta etapa é isolar **apenas a área útil do display**, removendo cabeçalhos do documento, logos externos, carimbos de rodapé, marcas d'água verticais (como *"UNCONTROLLED WHEN PRINTED"*) e qualquer borda branca externa.

1. **Detecção automática de moldura**
   - Clique em **Detectar molduras do lote** na barra lateral direita.
   - O algoritmo analisa objetos embutidos do PDF e a densidade visual da página para separar o display pelas calhas brancas e aparar as 4 bordas pixel a pixel, sem deixar margens brancas externas.
2. **Ajuste manual com precisão de pixel**
   - **8 alças arrastáveis:** passe o mouse sobre os **4 cantos** ou os **4 meios das bordas** do retângulo de recorte para redimensionar diretamente na tela.
   - **Lupa 4× e guias ao vivo:** enquanto arrasta qualquer alça ou desenha um novo recorte, o programa exibe linhas-guia em cruz, uma **lupa ampliada 4×** centrada no cursor e a leitura exata em pixels (`X, Y · L×A px`).
   - **Zoom e navegação:** use `Ctrl + roda do mouse` para aproximar da borda, `100%` para escala real pixel-a-pixel e `Space + arrastar` (ou botão do meio) para mover a imagem.
   - **Entrada numérica em `px` ou `%`:** alterne entre `px` e `%` na barra lateral para ajustar coordenadas inteiras em pixels ou percentuais com precisão de `0,01%`.
   - **Remover bordas brancas:** se desenhou um retângulo aproximado ao redor da tela, clique em **Remover bordas brancas** para encostar as 4 bordas exatamente no contorno do display.
   - **Travar proporção em 16:9:** útil quando o destino no PI Vision exige proporção fixa.
   - **Copiar recorte para selecionadas:** replica o enquadramento atual para todo o lote selecionado.
3. **Valores numéricos (OCR opcional nesta etapa)**
   - Expanda **VALORES NUMÉRICOS** e clique em **Reconhecer valores do lote (OCR)** para listar números dinâmicos detectados.
   - Marque os valores que devem ser apagados e desmarque os que devem ser preservados (ou use **Marcar valor** / **Preservar área** manualmente).

---

## Etapa 3 — Configurar e revisar

1. **Extrair tags e limpar valores**
   - A página aberta executa o reconhecimento automaticamente. Clique em **Extrair tags do lote (OCR)** para analisar as demais páginas pelo OCR duplo offline (**Paddle PP-OCRv5** + **OCRS**, além do texto nativo de PDFs) e gerar a prévia limpa.
   - A remoção usa **máscara de tinta por pixel** sobre o fundo local do indicador: somente os dígitos numéricos confirmados são apagados, preservando unidades (`DegC`, `Bar`), estados (`OPEN`, `RUNNING`), tags, bordas, gradientes e tubulações.
   - Candidatos sem concordância entre os dois motores ficam desmarcados (`revisar`) para confirmação manual.
2. **Modos de visualização**
   - **Dois painéis:** exibe **ORIGINAL** à esquerda e **NORMALIZADA** à direita. Com **Sincronizar zoom** ativo, dar zoom ou mover um painel acompanha o outro. Use `⛶` para expandir em tela cheia.
   - **Comparação:** sobrepõe as duas imagens com uma divisória vertical interativa. As camadas usam exatamente o mesmo recorte e rotação. Arraste a alça central `↔` diretamente na imagem (ou use o controle deslizante no topo) para comparar pixel a pixel. Arraste o fundo para navegar quando houver zoom; a divisória permanece acessível na área visível. As marcações de OCR ficam nos dois painéis para manter a comparação limpa.
3. **Configurações, Presets e Pós-Processamento**
   - **Presets rápidos:** aplique em um clique **Padrão AVEVA PI Vision #C0C0C0**, **PDF Escaneado / JPG** ou **Original**.
   - **Limpeza automática Experion → PI Vision:** remove barras de sistema do Experion preservando o título do processo, triângulos `▲`/`▼`, neutraliza selos vermelhos (`PSD`, `U`, `T`, `R`, `L`), limpa réguas de nível em vasos, timers (`02:00:00`), flags (`B`, `L`, `H`, `LL`, `HH`, `M`, `SI`, `MOS`, `MSUO`), `0%` de válvulas e controles superiores direitos (`SHOW FQI`, `CTRL : FPSO | IOC`), preservando tags, `MODULE 3P/4P`, `DAY/CUM` e unidades.
   - **Ordem do pipeline e filtros:** `Recorte → Denoise Bilateral (se ativo) → Limpeza OCR/Inpainting → Area Filter → Real-ESRGAN / Lanczos3 → Background Snap → Dark-Boost → Unsharp Mask → Grayscale Guard`.
   - **Ajustes Avançados & QA Gate:** calibre Bilateral Denoise (com slider de intensidade e valor editável), Dark-Boost (apenas pixels escuros `< 110`), Força/Raio (`σ`) do Unsharp Mask e modo de Super-resolução (`Automático <1400 px`, `Forçar Ativado` ou `Desativado`), com botão **Restaurar Padrão** e checagem ao vivo no painel **QA Review**.
   - **Fundo e resolução:** escolha fundo **Original**, presets, código HEX ou **Conta-gotas** e selecione resoluções incluindo `3072×1806` (PI Vision padrão) e `3702×1940` (Experion).
4. **Revisão de regiões, caixas manuais e sessões antigas**
   - Cada categoria tem cor própria na legenda: **Tag**, **Remover** (valor), **Unidade**, **Proteger** e **Rótulo**.
   - Áreas genéricas ou sessões antigas sem confirmação numérica (`numeric_only`) não apagam retângulos e bloqueiam a exportação até que o OCR seja reexecutado ou o número seja confirmado no editor de regiões.
   - Passe o mouse sobre qualquer caixa para ver seu tipo, texto e estado; clique para editar no painel lateral ou pressione **`Delete`** para remover.
   - Clique em **Salvar lista de tags…** para exportar a tabela de tags originais em `.xlsx` ou `.txt` a qualquer momento.

---

## Etapa 4 — Exportar ZIP (JPG e PNG)

1. **Escolha de resolução e formato**
   - Selecione a resolução na tela principal ou na barra lateral direita.
   - Escolha o **Formato das imagens**:
     - **JPG compacto:** qualidade `92–95%`, perfil sRGB, otimizado abaixo de `2 MB`.
     - **PNG sem perdas:** perfil sRGB, sem artefatos de compressão e sem limite de `2 MB` (ideal para textos pequenos e linhas finas).
     - **JPG + PNG sem perdas:** inclui os dois arquivos no ZIP (se algum JPG exceder `2 MB`, o PNG sem perdas é mantido com aviso).
2. **Lista de tags e lote**
   - Escolha se deseja incluir `tags/Lista_Tags_Original.txt` e/ou `tags/Lista_Tags_Original.xlsx`.
   - Clique em **Exportar N telas em um ZIP →**. O pacote gerado contém:
     - `displays/Tela_0001_Clean.jpg` e/ou `displays/Tela_0001_Clean.png`
     - `tags/Lista_Tags_Original.txt` e/ou `tags/Lista_Tags_Original.xlsx`
     - `manifest.json` e `LEIA-ME.txt`

---

## Atalhos de teclado e mouse

| Atalho / Ação | Função |
|---|---|
| `Ctrl + O` | Adicionar arquivos |
| `Ctrl + S` | Salvar sessão (`.pivision`) |
| `Ctrl + Z` | Desfazer última alteração |
| `Ctrl + 0` | Ajustar imagem à janela (`Ajustar`) |
| `Ctrl + Roda` | Zoom centrado |
| `Space + Arrastar` / `Botão do meio` | Mover imagem com zoom (pan) |
| `Alt + ←` / `PgUp` | Tela selecionada anterior |
| `Alt + →` / `PgDn` | Próxima tela selecionada |
| `Delete` | Excluir caixa/região selecionada |
| `Duplo clique` (Etapa 1) | Marcar cartão e abrir Etapa 2 |
| `Esc` | Fechar modal / cancelar ferramenta ativa |
| `F1` | Abrir ou fechar ajuda passo a passo |

# Guia de uso — HMI Migration Tool 3.1.1

Revisado em **5 de dezembro de 2026**. O app prepara fundos raster JPG/PNG para displays industriais. Este guia corresponde à **3.1.1**, com [CI Windows aprovado](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127) para o commit `2e6ffe5`. Consulte o [estado atual](ESTADO_ATUAL.md) para o escopo da validação, as limitações e a distribuição.

## Instalar e iniciar

O pacote 3.1.1 está no [artefato HMI-Migration-Tool-Windows-x64](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127/artifacts/15934887372) da execução aprovada. Entre no GitHub para baixá-lo, extraia o artefato e depois o ZIP portátil contido nele. Consulte a [disponibilidade e os canais de download](ESTADO_ATUAL.md#validação-e-distribuição); a release pública 3.0.3 é anterior a esta versão.

Extraia o pacote completo e execute **HMI_Migration_Tool.exe**. Preserve `pdfium.dll`, `models/`, `licenses/` e os demais arquivos. Python, Word e Acrobat não são necessários para usar o pacote. No checkout, o atalho consulta `Cargo.toml` e exige o pacote local daquela versão.

O uso é offline, em Windows 10/11 x64. Escolha pt-BR/en-US e tema claro/escuro no topo. **Ajuda** / **F1** apresenta o fluxo dentro do app.

## 1. Selecionar telas

Use **Adicionar arquivos** (`Ctrl+O`) ou arraste os arquivos para a janela. Entradas: PDF, PNG, JPG/JPEG, BMP, TIF/TIFF e DOCX com imagens raster incorporadas. DOCX é tratado como uma coleção de imagens; não há renderização completa das páginas do Word. DOC antigo e imagens WMF/EMF incorporadas não fazem parte desse suporte.

Confira a seleção após importar. Use cartões, **Todas**, **Nenhuma**, filtro e intervalo, por exemplo `1, 3-5, 12`. Duplo clique em um cartão o seleciona e abre o recorte. Importar um documento não significa processar todas as páginas: confira o contador antes de iniciar um lote.

## 2. Delimitar display

Inclua a área de processo e o título desejado; exclua cabeçalhos, carimbos e rodapés externos. A detecção automática é um ponto de partida: revise as quatro bordas em cada tipo de documento.

- Use **Detectar molduras do lote** nas telas selecionadas e confira o resultado.
- Arraste as alças dos cantos ou dos meios das bordas. Guias, lupa e coordenadas ajudam durante o ajuste.
- Use campos em pixels ou percentual, proporção 16:9, **Remover bordas brancas** e **Copiar recorte para selecionadas** conforme o layout. A cópia precisa de conferência quando as telas diferem.
- Use zoom, **100%**, **Ajustar** e navegação para conferir os limites. A limpeza não recupera um título excluído manualmente do recorte.

Em **Valores numéricos**, reconheça o lote, marque números que devem desaparecer e desmarque os que devem permanecer. **Marcar valor** e **Preservar área** corrigem decisões automáticas. O reconhecimento de uma marcação manual roda em segundo plano; confira seu resultado antes de exportar.

## 3. Configurar e revisar

### OCR, regiões e decisões manuais

A página aberta é analisada automaticamente. **Extrair tags do lote (OCR)** analisa as demais selecionadas. O reconhecimento combina Paddle PP-OCRv5, OCRS/RTen e, quando disponível, texto nativo do PDF.

O app diferencia tags, valores, unidades, rótulos, status e áreas protegidas. A limpeza numérica usa regiões confirmadas e o fundo local do indicador; candidatos sem confirmação suficiente precisam de revisão. Valores desmarcados e áreas protegidas representam decisões de preservação.

As opções são independentes: remover números, unidades, status/alertas, bordas coloridas, controles do Experion e preenchimentos de nível. Preservar uma unidade ou um status depende também dessas opções. A segmentação v10 pode complementar regiões que o OCR não detectou.

Uma decisão manual de preservar um valor prevalece sobre uma remoção numérica sobreposta, mesmo quando a confiança OCR da leitura preservada é baixa. Desligar a remoção global de valores mantém as máscaras numéricas inativas e retira o bloqueio de exportação causado somente por essas máscaras.

Clique em uma região para editar texto, tipo e estado. `Delete` remove a região selecionada quando o foco permite. Uma região genérica sem confirmação numérica não apaga um retângulo inteiro: com remoção de valores ativa, ela bloqueia a exportação até ser revisada ou resolvida no editor.

### Comparar e navegar

| Visualização | Uso |
|---|---|
| **Dois painéis** | Original e normalizada completos, com proporção preservada. **Sincronizar zoom** acompanha a navegação entre eles. |
| **Comparação** | Mesmo recorte e rotação nas camadas. Arraste a divisória `↔` na imagem ou o slider superior para revelar cada lado. |
| **100% / Ajustar / ampliar** | Escala real, enquadramento completo ou janela ampliada, com comandos junto às imagens. |

Na comparação ampliada, arraste o fundo para navegar; a divisória permanece acessível na área visível. Nos painéis de edição, use `Space+arrastar` ou o botão do meio para mover sem desenhar uma região. `Ctrl+roda` controla o zoom. As marcações de regiões ficam na visualização de edição, permitindo comparar sem caixas sobrepostas.

Confira números removidos e preservados, unidades, título, linhas finas, vasos, válvulas e contornos de campos. O ajuste à janela pode esconder resíduos: revise também a 100% e no arquivo exportado.

### Limpeza e pós-processamento

Os presets **Padrão AVEVA PI Vision #C0C0C0**, **PDF Escaneado / JPG** e **Original** são configurações iniciais. Confira as opções ativas após trocar de preset.

As heurísticas de Experion tratam barras de sistema, controles, alarmes, badges e preenchimentos de nível. O fluxo preserva o título do processo. A limpeza depende da geometria e dos pixels; nem todo estado, timer ou símbolo será identificado corretamente em todas as telas.

O fluxo prepara o recorte/chrome, calcula a segmentação opcional, aplica denoise quando ativo, limpa regiões/controles e faz a limpeza complementar do v10 antes das conversões finais de fundo e geometria. No ajuste para a saída, entram redimensionamento, Background Snap, Dark-Boost, Unsharp Mask e Grayscale Guard, conforme suas condições/configurações. A implementação detalhada está em `processing.rs`.

Os sliders ajustam denoise bilateral, reforço de escuros, intensidade/raio da nitidez e inclinação, com valores editáveis. **Restaurar Padrão** repõe os ajustes daquele grupo. Denoise ou nitidez excessivos podem piorar letras pequenas ou linhas; compare com o original ao calibrar.

Escolha fundo original, presets, HEX ou conta-gotas e resolução de destino. Real-ESRGAN oferece Automático/Forçar/Desativado, mas exige um modelo separado compatível. Esse modelo de super-resolução não é o segmentador v10 e não integra o provisionamento padrão; na ausência dele, usa-se Lanczos3.

### Segmentação ONNX v10

O padrão é **Automático (canvas Silver)**, com confiança de **65%**. Automático verifica o fundo Silver; **Forçar Ativado** tenta outros fundos; **Desativado** mantém o fluxo sem v10.

A execução usa CPU. Classes estáticas acrescentam proteção; classes dinâmicas complementam valores, modos e alarmes. As opções globais de remover esses elementos continuam válidas. Badges exigem confiança maior ou apoio de uma caixa candidata; decisões manuais e remoções já confirmadas têm prioridade nos conflitos tratados.

A interface informa disponibilidade, carregamento ou falha. Ausência/erro mantém as heurísticas. O mapa recente é reutilizado nos ajustes de filtros; tiles sobrepostos tratam a imagem sem reduzir a resolução do recorte para a inferência. Isso não garante ausência de resíduos ou de contornos alterados.

Veja [arquivos, classes, hashes e testes do v10](SEGMENTACAO_ONNX_V10.md).

### QA e legibilidade

O QA Gate verifica critérios automáticos, como dimensões e indicadores residuais. Um resultado aprovado não atesta todos os números, textos e símbolos. Confira seus avisos junto com a comparação visual.

Se a imagem estiver borrada, confira a origem a 100%, reduza denoise/nitidez excessivos e compare com o preset Original. Se o v10 alterar um contorno, compare com Desativado e ajuste confiança ou preserve a área. Aumentar a saída não reconstrói informação ausente na origem.

## 4. Exportar ZIP

Escolha telas, resolução, formato e inventários TXT/XLSX. Resoluções: Full HD (1920×1080), 2K/QHD (2560×1440), 4K (3840×2160), 8K (7680×4320), PI Vision (3072×1806) e Experion (3702×1940).

| Formato | Comportamento |
|---|---|
| **JPG compacto** | Tenta da qualidade configurada (até 95) até 92, para ficar abaixo de 2.000.000 bytes. Se não couber, a tela falha; escolha PNG ou reduza a resolução. |
| **PNG sem perdas** | Preserva os pixels normalizados sem perdas por compressão e sem o limite do JPG. Não recupera detalhes perdidos na origem/limpeza. |
| **JPG + PNG sem perdas** | Inclui ambos quando possível. Se o JPG exceder o limite, mantém o PNG e registra aviso. |

O ZIP contém `displays/`, inventários opcionais em `tags/`, `manifest.json` e `LEIA-ME.txt`. Os nomes das imagens são derivados das telas. TXT reúne tags originais normalizadas; XLSX traz resumo único e detalhamento por tela, coordenadas e associações reconhecidas. Confira essas associações antes de configurar o PI Vision.

O relatório distingue telas solicitadas, exportadas e falhas. Um lote pode terminar parcialmente. ZIP existente não é sobrescrito; escolha outro nome. Com remoção de valores ativa, regiões genéricas bloqueantes precisam ser resolvidas antes da exportação. O manifesto registra a revisão da origem e se a segmentação foi efetivamente aplicada por tela.

O usuário importa os fundos e configura os objetos dinâmicos no PI Vision. Não há SVG, vetorização de equipamentos, aprovação formal por elemento ou lista mestra nesta versão.

## Salvar e reabrir uma sessão

**Salvar sessão** / `Ctrl+S` grava `.pivision`; **Abrir sessão** retoma configurações, recortes, regiões, seleções e referências às origens. Mantenha os documentos acessíveis: copiar só o projeto não transporta PDFs/imagens.

Sessões antigas recebem defaults para novas opções. A partir da 3.1.1, o reconhecimento também fica vinculado ao tamanho e à data de modificação da origem. Sessões antigas sem esse vínculo são revalidadas na primeira revisão. Uma origem alterada exige novo OCR: decisões manuais de preservar/remover são associadas aos números atuais, e regiões sem correspondência precisam de conferência. A inclinação ajustada manualmente permanece. Confira o recorte após substituir um documento. Idioma e tema ficam separados do projeto.

O salvamento usa arquivo temporário, sincronização e substituição atômica. Se falhar, o projeto anterior permanece. O histórico de desfazer mantém até 20 estados dentro de uma estimativa de 128 MiB, preservando ao menos um estado mesmo se ele exceder esse orçamento. Sliders do mesmo gesto compartilham um estado; trocar de controle ou terminar o gesto encerra esse agrupamento.

O cache de OCR guarda resultados automáticos para reduzir trabalho repetido, com invalidação conforme origem, texto PDF, modelos e pipeline. A versão de interface do app não invalida esse cache; a migração de chave da 3.1.1 pode causar uma primeira análise. Falhas parciais dos motores geram avisos e resultados degradados não são gravados nesse cache. O ganho depende da página e do computador; a primeira análise e a segmentação de uma nova imagem ainda têm custo. Aguarde essas etapas e confira a revisão antes de exportar.

## Atalhos

Ao digitar em campos, os atalhos podem ficar reservados ao editor de texto.

| Atalho | Ação |
|---|---|
| `Ctrl+O` | Adicionar arquivos. |
| `Ctrl+S` | Salvar sessão. |
| `Ctrl+Z` | Desfazer alteração disponível no histórico. |
| `Ctrl+0` | Ajustar visualização à janela. |
| `Ctrl+roda` | Zoom. |
| `Space+arrastar` / botão do meio | Mover imagem nos painéis de edição. |
| `Alt+←` / `PgUp` | Tela selecionada anterior nas etapas de recorte/revisão. |
| `Alt+→` / `PgDn` | Próxima tela selecionada nessas etapas. |
| `Delete` | Excluir região selecionada. |
| Duplo clique em cartão | Selecionar e abrir o recorte. |
| `Esc` | Fechar modal/cancelar ferramenta, conforme o contexto. |
| `F1` | Abrir/fechar ajuda. |

## Diagnóstico rápido

| Situação | Conferência |
|---|---|
| Número permaneceu | Opção global de remoção, região/candidato, confirmação e decisão manual. |
| Unidade/linha afetada | Remoção de unidades/status, filtros, área protegida e comparação v10 ligado/desligado. |
| Título ausente | Inclusão no recorte e comparação com a origem. |
| v10 indisponível | Arquivos em `models/` e mensagem da interface; as heurísticas continuam. |
| Tela ausente no ZIP | Seleção, regiões bloqueantes, falhas/avisos e limite do JPG. |
| Sessão não encontra origem | Disponibilidade dos documentos referenciados. |

Veja o [manual rápido](../LEIA-ME.md), o [README técnico](../README.md) e o [estado atual](ESTADO_ATUAL.md).

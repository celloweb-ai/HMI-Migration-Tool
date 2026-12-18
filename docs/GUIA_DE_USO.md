# Guia de uso — HMI Migration Tool 4.1

O fluxo da versão 4.1.2 compreende seleção, recorte, configuração/revisão e exportação de fundos raster para Experion PKS e PI Vision.

## Navegação e controles

O cabeçalho reúne Privacidade, idioma, tema claro/escuro, Ajuda e Sobre. A barra abaixo contém as quatro etapas e indica a etapa atual. Os temas pérola e grafite usam cartões elevados, seleções rebaixadas e contornos de foco visíveis.

Use Tab/Shift+Tab para mover o foco e Espaço/Enter nos controles nativos. Nos sliders, arraste o botão circular ou use as setas quando o trilho estiver em foco; o campo numérico ao lado aceita edição direta. Controles desabilitados permanecem inativos. Na comparação, arraste a divisória para revelar cada imagem; os botões de zoom e enquadramento ficam junto às imagens.

## Entradas

PDF, PNG, JPG/JPEG, BMP, TIF/TIFF e imagens raster de DOCX. Não há importação de WebP, GIF, EMF ou WMF.

## Revisão

Inclua o título no recorte. A normalização centraliza as letras originais na faixa do título, sem mudar a fonte. Uma preservação manual nessa faixa impede a movimentação. O preset Original conserva a posição da origem. Confira regiões de valor e preserve selos estáticos. Use Dois painéis ou Comparação, zoom, divisória e arraste para avaliar os pixels. Os controles ficam na área das imagens. Uma região numérica sem confirmação não autoriza repintar um retângulo inteiro.

Marque os valores a remover e desmarque os que devem permanecer. A preservação manual tem prioridade sobre uma remoção sobreposta. Os identificadores PSD/HIPPS/ESD e os limites L/LL/H/HH permanecem por padrão. Com a remoção de estados dinâmicos, o fundo colorido de acionamento dos selos é neutralizado e as letras passam a tinta escura sobre a superfície neutra. A ação é registrada no inventário; não representa uma inferência de estado operacional. O preset Original mantém as cores da origem. Em sessões antigas que guardam a política de preservação, escolha **Neutralizar selos PSD/HIPPS/ESD** ou reaplique o preset PI Vision.

O M de modo/MOS é removido junto com os estados dinâmicos quando reconhecido dentro do campo, preservando a unidade e a moldura. Leituras percentuais no fundo junto a válvulas exigem reconhecimento confirmado; sua remoção depende das opções de valores e estados dinâmicos.

O preset Original desliga limpeza e filtros. Os demais presets oferecem remoção numérica, estados dinâmicos e bordas. Os padrões de controles Station são configuráveis (`CTRL:*`, `SHOW *`, `LOCAL`, `REMOTE`); `*` ao final representa prefixo. A segmentação é complementar e opcional.

## Qualidade e fundo

PDFs são renderizados com PDFium em alta definição, respeitando o orçamento de pixels. Raster mantém os pixels nativos para OCR e limpeza. ICC RGB/cinza é convertido a sRGB; mídia DOCX respeita recorte, rotação e espelhamento da ocorrência.

Escolha Original, Silver #C0C0C0, ISA-101 #D9D9D9 ou PI Vision Dark #1E1E1E. Hex e conta-gotas acompanham a mesma cor. O denoise é opcional e ocorre após o reconhecimento; Dark-Boost protege o fundo; nitidez é opt-in; Grayscale Guard acompanha apenas o modo monocromático; a uniformização do fundo é a última passagem. Ampliação não recria detalhes ausentes na origem.

## Inventário separado

Na etapa 3, exporte CSV UTF-8, XLSX ou JSON. As caixas normalizadas e em pixels se referem exatamente à imagem final após crop, trim, deskew e letterbox. Preserve os IDs, origem e geometria ao editar. Altere as coordenadas normalizadas ou em pixels; se alterar ambas, devem concordar. A importação valida o arquivo inteiro antes de modificar a revisão e recusa origens alteradas ou coordenadas incompatíveis. Veja [templates](../templates/README.md).

Placeholders Off/contorno/preenchimento neutro podem marcar áreas numéricas removidas. Eles respeitam a região confirmada e as proteções estáticas.

## Exportação

O ZIP da etapa 4 contém exclusivamente PNG ou JPG normalizados. PNG é o padrão. JPG aceita qualidade ajustável sem teto de 2 MB. Resoluções: PI Vision 3072×1806, Experion 3702×1940, Full HD 1920×1080, QHD 2560×1440 e UHD 3840×2160. O enquadramento preserva proporções. A revisão exibe as mesmas dimensões finais usadas na exportação.

## Privacidade e diagnóstico

O processamento é local. O cache OCR estável usa SHA-256 da origem, motor e modelos. A opção somente RAM impede persistência do cache de OCR e miniaturas; Limpar cache remove arquivos conhecidos do cache, preservando documentos, sessões e inventários. Sessões continuam referenciando os arquivos originais.

CPU é o caminho padrão em máquinas sem GPU dedicada adequada. DirectML usa runtime próprio; falhas de sessão permitem fallback CPU. `HMI_MIGRATION_FORCE_CPU=1` força CPU; `HMI_MIGRATION_DIRECTML=1` permite ensaio explícito em GPU integrada. Não há medição concluída de aceleração GPU nesta rodada.

## Estado da implementação

Veja a [matriz da refatoração](REFATORACAO_4.0.md), o [contrato opcional](SEGMENTACAO_ONNX.md) e as verificações em [Estado atual](ESTADO_ATUAL.md) e [Validação 4.1](VALIDACAO_4.1.md).

## Sessões e privacidade na 4.1.1

Abrir outro projeto oferece salvar, descartar ou cancelar quando houver alterações. Uma importação malsucedida mantém o projeto atual. O OCR automático passa a sinalizar alterações pendentes de salvamento; editar regiões invalida o sucesso de uma exportação anterior.

As miniaturas novas usam um subdiretório exclusivo. A limpeza também reconhece o antigo diretório padrão do app. PNGs legados na raiz de uma pasta de cache personalizada exigem revisão manual: o aplicativo não presume que esses arquivos pertençam a ele.

O cancelamento é cooperativo entre tiles e lotes de reconhecimento. Uma chamada nativa já em andamento pode precisar terminar antes de o pedido ser concluído.

Veja [Instaladores Windows](INSTALADORES_WINDOWS.md) para MSI/Setup, [Qualidade 4.1.2](QUALIDADE_4.1.2.md) para a limpeza visual e [Correções da auditoria](CORRECOES_AUDITORIA_4.1.1.md) para os 23 findings anteriores.

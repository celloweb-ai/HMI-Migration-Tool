# Estado atual — HMI Migration Tool 4.1.4 em desenvolvimento

Fontes em **4.1.4 em desenvolvimento**, pipeline interno **15**, reconhecimento **v8**, branch `fix/valve-status-square`. A base publicada é a [4.1.3](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v4.1.3), que contém as correções dos [21 achados](CORRECOES_AUDITORIA_4.1.3.md). Aprovação de versões anteriores não valida esta rodada.

## Fluxo e saída

**Selecionar telas → Delimitar → Revisar e exportar.** Confirmar recortes inicia a preparação automática, priorizando o foco. Comparações prontas são liberadas por tela. O progresso distingue OCR efetivo, reaproveitamento e preparação da comparação. Exportar ZIP valida a revisão e pede o destino na mesma etapa.

O pacote contém PNG sem perdas e JPG de qualidade 100 por tela, mais Tags.xlsx consolidado. O perfil é fixo em 3072 × 1806 px, com proporções preservadas. PNG usa os mesmos pixels da prévia. A planilha de tags é automática; inventário de edição CSV/XLSX/JSON continua secundário.

Sessões antigas revalidam análises e conservam decisões manuais compatíveis. Inventários schema 2 usam UID e revisão; schema 1 precisa ser reexportado para edição. A integração opcional de segmentação foi retirada integralmente; modelos Paddle e ONNX Runtime permanecem como dependências do OCR.

## Validação local

A rodada 4.1.4 acrescenta regressões para alertas quadrados junto a válvulas, R/U/T/O vazados, ponteiro de nível achatado, preenchimentos cinza de válvulas, BAD, limites L/LL/H/HH e franjas numéricas. A nova regra de limites substitui a preservação automática anterior somente para limites confirmados e selecionados; unidades e regiões mantidas manualmente continuam protegidas. Consulte o [registro das correções gráficas](CORRECOES_GRAFICAS_4.1.4.md).

A suíte completa desta rodada passou com **262 testes Rust**, **1 teste CLI** e **17 testes Python**, sem falhas. Os 13 testes Rust ignorados requerem execução explícita com assets, fixtures locais ou diagnóstico e não são contados nesses 262. A aceitação de preparação com OCR real foi executada separadamente e passou, verificando reaproveitamento e igualdade entre prévia e PNG exportado. `cargo fmt --all -- --check`, Clippy com `-D warnings` e a checagem de neutralidade passaram. A base de dependências não mudou; o CI mantém audit e deny com sua própria base atualizada.

MOS e alarmes L/LL/H/HH têm seleção por ocorrência, localização na imagem, persistência na sessão e desfazer/refazer. As regressões verificam retirada e manutenção de cada tipo com a limpeza geral de status desligada, preservando exatamente os indicadores mantidos. O executável portátil passou na aceitação offline e em 20 cenários de interface, sem erros nem gravação de preferências. A integridade do ZIP e a presença dos scripts de desbloqueio foram verificadas.

As duas referências reais locais passaram no QA final, com zero regiões numéricas ou dinâmicas residuais, zero pixels protegidos ou bordas estáticas danificados e zero resíduos vermelhos, amarelos ou ciano nos critérios do QA. A inspeção também conferiu pixels dos casos relatados, unidades preservadas, quadrados R/U/T/O vazados e os contornos de válvulas e níveis. Isso valida essas amostras; não certifica documentos não examinados. Os documentos e suas capturas permanecem fora do Git.

As regressões cobrem identidade, origem, decisões pendentes, geometria rotacionada, cache, fila, importação raster/TIFF, inspeção e CSV seguro. O pacote é testado com PNG idêntico à prévia, JPG de qualidade 100 e Excel com texto literal e coordenadas finais. Os ensaios gráficos incluem indicadores de nível vazios, contornos cinza de bombas, PSD, proteção manual e recuperação de percentuais junto a válvulas. Na referência local, os nove percentuais foram confirmados, incluindo os dois que escapavam da análise anterior. Isso não certifica telas não examinadas.

MSI e Setup passam a criar atalho na área de trabalho do usuário, além do Menu Iniciar. A geração WiX e a validação ICE de um pacote sintético passaram; os avisos ICE91 correspondem à instalação deliberadamente restrita ao usuário atual. O CI exercita instalação, destino dos atalhos, reparo após exclusão do atalho e remoção nas duas rotas, numa máquina descartável. O teste não instala nem desinstala o app na máquina do operador.

## Publicação e limites

Atualizar fontes não publica uma release nem substitui os pacotes no Drive ou na pasta de distribuição. A release distribuída é [4.1.3](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v4.1.3). Esta rodada trata as novas correções visuais; seus pacotes não foram publicados.

O CI Windows mantém Rust 1.99.1, fmt, Clippy, testes Rust/Python, aceitação com OCR real, audit, deny, neutralidade, portátil e instaladores. Não foram adicionadas dependências Rust/Python. GPU/DirectML, hardware diferente e uso com operadores não foram certificados nesta rodada. Fixtures de cliente não integram o repositório.

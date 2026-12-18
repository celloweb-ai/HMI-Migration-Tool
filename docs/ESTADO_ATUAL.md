# Estado atual — HMI Migration Tool 4.1.3

Fontes em **4.1.3**, pipeline interno **15**, branch `fix/audit-21`, com implementação e regressões dos [21 achados](CORRECOES_AUDITORIA_4.1.3.md). O [CI da branch](https://github.com/celloweb-ai/HMI-Migration-Tool/actions?query=branch%3Afix%2Faudit-21) registra a aceitação do commit publicado; aprovação de versões anteriores não valida esta rodada.

## Fluxo e saída

**Selecionar telas → Delimitar → Revisar e exportar.** Confirmar recortes inicia a preparação automática, priorizando o foco. Comparações prontas são liberadas por tela. O progresso distingue OCR efetivo, reaproveitamento e preparação da comparação. Exportar ZIP valida a revisão e pede o destino na mesma etapa.

O pacote contém PNG sem perdas e JPG de qualidade 100 por tela, mais Tags.xlsx consolidado. O perfil é fixo em 3072 × 1806 px, com proporções preservadas. PNG usa os mesmos pixels da prévia. A planilha de tags é automática; inventário de edição CSV/XLSX/JSON continua secundário.

Sessões antigas revalidam análises e conservam decisões manuais compatíveis. Inventários schema 2 usam UID e revisão; schema 1 precisa ser reexportado para edição. A integração opcional de segmentação foi retirada integralmente; modelos Paddle e ONNX Runtime permanecem como dependências do OCR.

## Validação local

A suíte completa da implementação passou com **245 testes Rust**, **1 teste CLI** e **17 testes Python**, sem falhas. Os 12 testes Rust ignorados requerem execução explícita com assets, fixtures locais ou diagnóstico; não são contados como aprovados. `cargo fmt --all -- --check` e Clippy com `-D warnings` passaram. As auditorias locais de dependências e licenças passaram com a base de advisories disponível; o CI consulta sua própria base atualizada.

As regressões cobrem identidade, origem, decisões pendentes, geometria rotacionada, cache, fila, importação raster/TIFF, inspeção e CSV seguro. O pacote é testado com PNG idêntico à prévia, JPG de qualidade 100 e Excel com texto literal e coordenadas finais. Os ensaios gráficos incluem indicadores de nível vazios, contornos cinza de bombas, PSD, proteção manual e recuperação de percentuais junto a válvulas. Na referência local, os nove percentuais foram confirmados, incluindo os dois que escapavam da análise anterior. Isso não certifica telas não examinadas.

MSI e Setup passam a criar atalho na área de trabalho do usuário, além do Menu Iniciar. A geração WiX e a validação ICE de um pacote sintético passaram; os avisos ICE91 correspondem à instalação deliberadamente restrita ao usuário atual. O CI exercita instalação, destino dos atalhos, reparo após exclusão do atalho e remoção nas duas rotas, numa máquina descartável. O teste não instala nem desinstala o app na máquina do operador.

## Publicação e limites

Atualizar fontes não publica uma release nem substitui os pacotes no Drive ou na pasta de distribuição. A release anterior é [4.1.2](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v4.1.2). Esta rodada solicita correções, testes e atualização do repositório.

O CI Windows mantém Rust 1.99.1, fmt, Clippy, testes Rust/Python, aceitação com OCR real, audit, deny, neutralidade, portátil e instaladores. Não foram adicionadas dependências Rust/Python. GPU/DirectML, hardware diferente e uso com operadores não foram certificados nesta rodada. Fixtures de cliente não integram o repositório.

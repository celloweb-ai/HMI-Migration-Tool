# Estado atual — HMI Migration Tool 4.1

Versão: **4.1.0**, baseada na 4.0.0. Atualização: **14 de dezembro de 2026**. A interface foi remodelada em estilo neumórfico; a base de processamento da 4.0 foi preservada. As verificações desta versão estão em [Validação 4.1](VALIDACAO_4.1.md); o benchmark anterior está em [Validação histórica 4.0](VALIDACAO_4.0.md). O [workflow Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml) mostra o status do commit publicado.

## Frentes

| Frente | Estado |
|---|---|
| Neutralidade e contrato opcional | Assets sintéticos, contrato declarativo, capturas neutras e gate da árvore atual/pacote. |
| Política de segurança e tipos semânticos | Selos e limites preservados por padrão; neutralização explícita e registrada; regressões aprovadas. |
| Imagens, resoluções e inventários | ZIP somente PNG/JPG, cinco resoluções, placeholders e CSV/XLSX/JSON separados implementados. |
| Fidelidade e geometria compartilhada | Fluxo comum de prévia/exportação/QA; título, ICC, DOCX, rotação, temas e escala cobertos por regressões. |
| OCR, deskew, privacidade e performance | PP-OCRv6 Tiny/Small, tiles nativos alinhados, rec-only, SHA-256 e modo RAM; mediana de OCR 80,3% menor no benchmark histórico da 4.0, sem nova medição na 4.1. |
| UI, arquitetura, testes e empacotamento | Temas pérola/grafite, cartões e controles neumórficos, cabeçalho separado da barra de etapas; 20 estados da interface conferidos; pacote novo exige integridade e aceitação do executável. |

## Evidências e limites

A última suíte completa passou com **154 testes unitários e um teste de CLI**, zero falhas e Clippy sem avisos. O contrato ONNX sintético também passou em execução própria. Os 15 testes Python também passaram, incluindo remoção real de MOTW no Windows. Cinco testes adicionais dependem do PDF real, indisponível neste checkout.

O portátil passou nas 15 verificações de OCR/exportação e renderização, incluindo PSD, identidade de pixels, fundo sem halos e coordenadas finais. O relatório `self-test.json`, a integridade das DLLs e o gate de neutralidade foram conferidos no pacote gerado.

O benchmark histórico da 4.0 usa uma captura raster real e um fixture PT-BR, com CPU, mesmas configurações e cache isolado. A mediana de três rodadas passou de 41,663 s para 8,196 s, mantendo 43 tags e 21 valores correspondentes em texto/posição, sem valores extras. A inspeção dos pixels confirmou o título e a limpeza dos valores confirmados; candidatos ambíguos ficam para revisão manual. PT-BR: 13/13 itens. Não há resultado concluído de aceleração DirectML nem validação do PDF original completo nesta rodada.

As auditorias de dependências e licenças passaram novamente na 4.1, sem alterações de dependências. As atualizações dos parsers JSON/planilhas e da biblioteca de fontes ocorreram na 4.0. Permanecem seis avisos de manutenção de dependências transitivas sem atualização corretiva disponível; nenhuma vulnerabilidade foi suprimida para aprovar os checks.

O fixture de segmentação é sintético e não treinado. Não há pesos de cliente na distribuição nova. O gate inspeciona arquivos atuais versionados e o pacote; histórico Git e artefatos anteriores exigem tratamento separado.

O achado N16 mantém o escopo existente de importação. Leia [Refatoração 4.0](REFATORACAO_4.0.md) para a cobertura dos demais achados e das verificações.

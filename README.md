# HMI Migration Tool 4.0

[![CI Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml/badge.svg)](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml)

Aplicativo desktop Rust para preparar fundos raster de displays Honeywell Experion PKS e AVEVA PI Vision. A versão **4.0.0** reúne a refatoração de segurança, fidelidade, OCR e exportação. A aceitação e a publicação desta branch são registradas em [Estado atual](docs/ESTADO_ATUAL.md).

Entradas mantidas: PDF, PNG/JPG/JPEG/BMP/TIF/TIFF e imagens raster incorporadas em DOCX. WebP, GIF, EMF e WMF não integram o escopo. Os documentos e inventários do usuário permanecem locais.

## Refatoração 4.0

O ZIP exportado contém somente imagens **PNG sem perdas (padrão)** ou **JPG**. As resoluções disponíveis são PI Vision 3072×1806 (padrão), Experion 3702×1940, Full HD 1920×1080, QHD 2560×1440 e UHD 3840×2160. A proporção da origem é preservada por letterbox; não há limite artificial de 2 MB para JPG.

Prévia, exportação, inventários e QA compartilham a geometria de recorte, remoção de barras, rotação e enquadramento final. O título e os selos PSD/HIPPS/ESD e limites L/LL/H/HH são preservados por padrão. A limpeza numérica exige confirmação e respeita as áreas preservadas manualmente.

O OCR usa **PaddleOCR PP-OCRv6 Tiny + Small multilíngue**, em tiles nativos sobrepostos, confirmação rec-only em lote e aproveitamento de texto vetorial PDF. O cache usa SHA-256 e pode ser limpo ou limitado à RAM. DirectML é opcional, com runtime separado e fallback CPU; a medição de desempenho disponível foi feita em CPU. Veja [Refatoração 4.0](docs/REFATORACAO_4.0.md).

Na comparação local de três rodadas, a mediana de OCR caiu de 41,7 s para 8,2 s (**80,3%**), mantendo 43 tags e os 21 valores confirmados da referência. O fixture PT-BR teve 13/13 itens reconhecidos. O [relatório de validação](docs/VALIDACAO_4.0.md) descreve método, testes e limites.

Na etapa 3, os inventários CSV UTF-8, XLSX e JSON são exportados/importados separadamente do ZIP. Sessões guardam referências às origens e decisões de revisão; não incorporam os documentos. Os [templates](templates/README.md) descrevem os formatos.

## Modelo opcional de segmentação

Nenhum modelo treinado em documentos de cliente é distribuído. O fluxo OCR/heurístico funciona sem segmentação. Um modelo local autorizado usa `hmi_canvas_seg.onnx` e `hmi_canvas_seg.json`, com SHA-256, licença e mapa de classes declarativo. A ação das classes estáticas é `preserve_static`; a redistribuição é desligada por padrão.

O fixture ONNX em `tests/fixtures/` é sintético, não treinado, e serve apenas para validar o contrato de inferência. Não é um modelo de segmentação para uso em produção.

## Desenvolvimento

Use Windows 10/11 x64, Rust 1.99.1 e Python 3.11+. Provisione assets com `python tools/fetch_assets.py`, valide com `tools/build.ps1` e gere a distribuição com `python tools/package.py`. Regenerar imagens sintéticas exige Pillow. O pacote portátil inclui runtimes, modelos públicos, licenças e relatório de autoteste, funcionando sem download durante o uso.

Os checks incluem fmt, Clippy sem avisos, testes Rust/Python, contrato ONNX sintético, cargo-audit, cargo-deny, integridade dos assets e aceitação do executável portátil. O autoteste `HMI_Migration_Tool.exe --self-test <nova-pasta>` valida OCR real, exportação, pixels, selos, ausência de halos e coordenadas finais sem abrir a interface.

O CI verifica neutralidade da árvore versionada e do pacote. A neutralidade da árvore atual não remove arquivos de commits, tags ou artefatos históricos.

## Documentação

- [Guia de uso](docs/GUIA_DE_USO.md)
- [Manual rápido](LEIA-ME.md)
- [Estado atual](docs/ESTADO_ATUAL.md)
- [Validação 4.0](docs/VALIDACAO_4.0.md)
- [Segmentação opcional](docs/SEGMENTACAO_ONNX.md)
- [Histórico](CHANGELOG.md)

## Licenças

Código do app: MIT. Pesos e runtimes públicos mantêm suas licenças e atribuições. Os textos de terceiros são preservados no pacote.

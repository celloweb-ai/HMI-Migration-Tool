# HMI Migration Tool 4.0

Aplicativo desktop Rust para preparar fundos raster de displays Honeywell Experion PKS e AVEVA PI Vision. A migração para **4.0.0 está em andamento** nesta branch. Os builds intermediários não representam a distribuição final validada.

Entradas mantidas: PDF, PNG/JPG/JPEG/BMP/TIF/TIFF e imagens raster incorporadas em DOCX. WebP, GIF, EMF e WMF não integram o escopo. Os documentos e inventários do usuário permanecem locais.

## Refatoração 4.0

O trabalho abrange neutralidade dos assets, preservação de selos de segurança, saída ZIP somente com imagens PNG/JPG, inventários separados, geometria final compartilhada, OCR único multilíngue e cache configurável. O progresso é registrado em [Refatoração 4.0](docs/REFATORACAO_4.0.md).

## Modelo opcional de segmentação

Nenhum modelo treinado em documentos de cliente é distribuído. O fluxo OCR/heurístico funciona sem segmentação. Um modelo local autorizado usa `hmi_canvas_seg.onnx` e `hmi_canvas_seg.json`, com SHA-256, licença e mapa de classes declarativo. A ação das classes estáticas é `preserve_static`; a redistribuição é desligada por padrão.

O fixture ONNX em `tests/fixtures/` é sintético, não treinado, e serve apenas para validar o contrato de inferência. Não é um modelo de segmentação para uso em produção.

## Desenvolvimento

Use Windows x64, Rust 1.99.1 e Python 3.11+. Provisione assets com `python tools/fetch_assets.py`, valide com `tools/build.ps1` e gere a distribuição com `python tools/package.py`. Regenerar imagens sintéticas exige Pillow.

O CI verifica neutralidade da árvore versionada e do pacote. A neutralidade da árvore atual não remove arquivos de commits, tags ou artefatos históricos.

## Documentação

- [Guia de uso](docs/GUIA_DE_USO.md)
- [Manual rápido](LEIA-ME.md)
- [Estado atual](docs/ESTADO_ATUAL.md)
- [Segmentação opcional](docs/SEGMENTACAO_ONNX_V10.md)
- [Histórico](CHANGELOG.md)

## Licenças

Código do app: MIT. Pesos e runtimes públicos mantêm suas licenças e atribuições. Os textos de terceiros são preservados no pacote.

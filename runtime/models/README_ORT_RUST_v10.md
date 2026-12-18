# Modelos OCR locais — HMI Migration Tool 4.1.3

Os modelos OCR públicos são provisionados por `tools/fetch_assets.py`, a partir de `runtime/asset-manifest.json`, com verificação SHA-256. São necessários o detector PP-OCRv6 Tiny, o reconhecedor PP-OCRv6 Small, o dicionário e o ONNX Runtime. DirectML é opcional; CPU continua disponível.

O nome deste arquivo foi conservado para compatibilidade de links antigos. A integração opcional de segmentação foi retirada: não instale pesos ou contratos dessa integração. Essa retirada não afeta os modelos do OCR nem autoriza apagar a pasta `models` ou as DLLs do pacote.

Consulte o [estado atual](../../docs/ESTADO_ATUAL.md), o [guia de uso](../../docs/GUIA_DE_USO.md) e o [registro de retirada da segmentação](../../docs/SEGMENTACAO_ONNX.md).

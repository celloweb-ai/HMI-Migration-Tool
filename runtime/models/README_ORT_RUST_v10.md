# Arquivos ONNX v10 — HMI Migration Tool 3.1.0

Revisado em **4 de dezembro de 2026**. Este diretório contém o modelo UARU v10 e seus metadados, já versionados. A execução do v10 é opcional no app: ausência ou falha mantém as heurísticas.

A documentação canônica está em [Segmentação ONNX v10](../../docs/SEGMENTACAO_ONNX_V10.md), também incluída em docs/ nos pacotes gerados. Ela descreve arquivos/hashes, tensores, classes, modos, cache, regras de colaboração, testes e limitações.

Na versão 3.1.0, o backend configurado é CPU, com tiles sobrepostos e confiança padrão de 65%. O modelo auxilia OCR e heurísticas; não habilita DirectML/GPU nem vetoriza símbolos. As métricas do JSON descrevem a avaliação de origem e não garantem precisão ou latência do aplicativo.

O [Prompt](Prompt) preserva a solicitação original identificada como histórica. Para funcionalidades e validações atuais, consulte [Estado atual](../../docs/ESTADO_ATUAL.md).

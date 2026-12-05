# Arquivos ONNX v10 — HMI Migration Tool 3.1.1

Revisado em **5 de dezembro de 2026**. Este diretório contém o modelo UARU v10 e seus metadados, já versionados. A execução do v10 é opcional no app: ausência ou falha mantém as heurísticas.

Na 3.1.1, o contrato real do modelo, o provisionamento por hashes e a aceitação do portátil foram aprovados no [CI do commit `2e6ffe5`](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127). O [artefato portátil dessa execução](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127/artifacts/15934887372) inclui os assets v10 verificados.

A documentação canônica está em [Segmentação ONNX v10](../../docs/SEGMENTACAO_ONNX_V10.md), também incluída em docs/ nos pacotes gerados. Ela descreve arquivos/hashes, tensores, classes, modos, cache, regras de colaboração, testes e limitações.

Na versão 3.1.1, o backend configurado é CPU, com tiles sobrepostos e confiança padrão de 65%. O modelo auxilia OCR e heurísticas; não habilita DirectML/GPU nem vetoriza símbolos. As métricas do JSON descrevem a avaliação de origem e não garantem precisão ou latência do aplicativo.

Os arquivos `.onnx` e `.json` usam o atributo Git `-text` para preservar os bytes e os SHA-256 no checkout Windows. Atualizar este README ou o guia não exige alterar ou reformatar esses assets.

O [Prompt](Prompt) preserva a solicitação original identificada como histórica. Para funcionalidades e validações atuais, consulte [Estado atual](../../docs/ESTADO_ATUAL.md).

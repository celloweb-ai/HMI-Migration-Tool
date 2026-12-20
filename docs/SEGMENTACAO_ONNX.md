# Preenchimentos neutros — modelo v12 incorporado

Na versão 4.1.5, o modelo v12 auxilia automaticamente a normalização dos preenchimentos cinza. Está incorporado ao executável e usa o runtime CPU já distribuído com o OCR. Não há download, seletor, preferência ou instalação separada. A antiga segmentação opcional, retirada em 4.1.3, não foi restaurada.

O OCR reconhece texto; o modelo v12 propõe clareamento de superfícies neutras. Textos reconhecidos, unidades, contornos e áreas protegidas vetam a alteração. Prévia, QA e exportação executam o mesmo caminho. Erros na inferência não produzem uma imagem parcialmente modificada nem liberam uma exportação sem QA.

Veja o [contrato e os testes de integração](INTEGRACAO_MODELO_V12.md), a [validação comparativa do treinamento](AVALIACAO_SEGMENTACAO_RESIDUAL.md) e o [guia de uso](GUIA_DE_USO.md).

As [ferramentas de treinamento](../tools/model_training/README.md) permanecem separadas do aplicativo. Documentos, imagens extraídas, anotações, checkpoints e evidências privadas ficam em `.dev/`, fora do Git e dos pacotes. Um ganho restrito aos preenchimentos anotados não significa melhoria do OCR nem validação de todos os pixels.

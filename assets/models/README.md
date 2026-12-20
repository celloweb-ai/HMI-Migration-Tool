# Modelo de preenchimentos neutros v12

`neutral_fill_v12.onnx` é o asset de inferência incorporado ao executável por
`include_bytes!`. Não é carregado de uma pasta externa. O arquivo JSON adjacente
fixa SHA-256, geometria, normalização e limiar. O JSON de referência contém
somente um exemplo sintético público, verificado em ONNX Runtime CPU independente.

O treinamento adicionou uma cabeça de preenchimentos aos pesos fornecidos para
o projeto, preservando as sete saídas originais. A promoção para distribuição
alterou somente identificação em metadados; operações e pesos permanecem
idênticos ao modelo validado. A licença MIT do código não altera direitos ou
termos dos pesos de origem. Os documentos, imagens e anotações de treinamento
não acompanham este asset.

O controlador Rust usa exclusivamente `fill_probs`, limiar fixo 0,95 e as
proteções do aplicativo. Não remove textos por decisão do modelo. Veja
[integração e limites](../../docs/INTEGRACAO_MODELO_V12.md).

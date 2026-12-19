# Validação ampliada da candidata de preenchimentos v12

A candidata v12 passou no critério experimental de ganho residual em telas
inéditas. Este relatório registra a avaliação anterior à integração. O modelo
de inferência foi incorporado ao aplicativo 4.1.5 conforme o [contrato de
integração](INTEGRACAO_MODELO_V12.md); dados e imagens comparativas permanecem
na entrega local.

Foram usadas 84 telas, incluindo 52 novas em relação à rodada anterior: 44 para
treino, 24 para validação e 16 para teste em um documento separado. As anotações
parciais contêm 730 regiões ativas e 17 excluídas por dúvida ou escopo. Foram
revisadas pelo assistente, sem adjudicação independente por operador.

O teste foi auditado contra todas as 44 telas anteriores, excluindo imagens
iguais e layouts repetidos antes do treinamento. Pesos, referência anterior,
protocolo, dados e auxiliares de pré-processamento foram congelados antes da
primeira inferência nas 16 telas finais. Nenhuma política foi ajustada depois
desse teste.

Essas 16 telas agora são conhecidas. Uma próxima rodada deverá reservar outro
teste e auditar a novidade contra todos os manifestos já avaliados.

## Resultado no teste inédito

| Medida | Referência sem v12 | Candidata v11 | Candidata v12 |
|---|---:|---:|---:|
| Pixels de preenchimento anotados claros | 91,16% | 94,87% | 95,34% |
| Objetos com pelo menos 90% de limpeza | 21/31 | 27/31 | 28/31 |
| Alterações adicionais em pixels anotados para preservar | Referência | 239 | 0 |

Em relação à referência, a v12 removeu 204 dos 431 pixels residuais anotados:
redução de **47,33%**, com benefício em **5 das 16 telas**. O ganho absoluto foi
4,18 pontos percentuais. Em relação à v11, houve mais 23 pixels-alvo clareados e
foram evitadas as 239 alterações indevidas observadas nas regiões de preservação.

O intervalo exploratório de 95% do delta absoluto, por 10.000 reamostragens de
páginas, foi de +1,583 a +15,344 pontos percentuais. A candidata atendeu aos
critérios declarados: redução residual de pelo menos 25%, benefício em pelo menos
três telas inéditas, limite inferior positivo e zero dano adicional medido nas
proteções. O intervalo não elimina correlação entre famílias de telas.

Persistem três objetos do teste com preenchimento residual, todos vetados pelas
proteções existentes. Na validação, permaneceram nove vetos e um pequeno
preenchimento com baixa confiança. Esses casos estão registrados na entrega;
as proteções não foram afrouxadas para aumentar o ganho.

## Treinamento e regressões

Foi treinada apenas a cabeça adicional de preenchimentos, com 11.297 parâmetros.
A normalização usa estatísticas do treino, e exemplos difíceis da candidata
anterior recebem peso adicional somente nesse conjunto. O treinamento terminou
após 31 épocas por platô de validação; o checkpoint escolhido foi o da época 19.
Os pesos e as sete saídas semânticas originais permaneceram inalterados. O OCR
não foi retreinado.

Uma rodada intermediária foi interrompida antes do teste para corrigir uma borda
RGB artificial vermelha nos patches. O treino final usa cinza neutro. As erosões
locais mantêm as mesmas máscaras da operação na imagem inteira. Resultados
neurais não finitos ou fora do contrato são rejeitados sem modificar pixels.

Os checks concluídos foram:

- `cargo fmt`, `cargo clippy` com `-D warnings` e `cargo test`, usando Rust MSVC 1.99.1: 408 testes unitários e um teste CLI aprovados; 16 testes opt-in ignorados na execução normal.
- Ferramentas de empacotamento: 17 testes Python aprovados.
- Ferramentas de treinamento e avaliação: 22 testes Python aprovados.
- Paridade independente entre PyTorch e ONNX Runtime CPU 1.23.0 aprovada, com deriva zero das saídas originais nos casos verificados.
- Geração de referências com OCR real e composição final: dois testes opt-in executados e aprovados.
- As 40 referências PNG finais coincidiram pixel a pixel com a prévia do app. A candidata não acrescentou alterações nos 18.445.280 pixels cobertos pelas máscaras finais de proteção.
- Todas as 11 regiões alteradas foram examinadas na imagem nativa e no PNG final, sem novos cortes observados de contornos, texto ou unidades nessas regiões.

## Escopo da evidência

As taxas descrevem preenchimentos anotados, não a acurácia da imagem inteira.
A referência usa canvases raster extraídos dos PDFs pela rota de imagens do app
com OCR real. Na rodada experimental, a importação direta do PDF completo e uma
integração de produção não foram exercitadas. DirectML/GPU não foi avaliado; o treino e a inferência
medidos usaram CPU. Pendências preexistentes de OCR e QA continuam separadas
destes resultados.

O código reproduzível do experimento está no [guia das ferramentas](../tools/model_training/README.md).
Esses limites descrevem a rodada experimental. A validação posterior da
integração é registrada separadamente. Somente o asset de inferência promovido
integra o aplicativo; checkpoints, rótulos, documentos e evidências detalhadas
permanecem fora do Git e dos pacotes.

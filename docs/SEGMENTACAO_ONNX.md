# Segmentação opcional — retirada em 4.1.3

A integração de segmentação foi removida a pedido do produto: código de inferência/contrato/cache, preferências, instalador, provisionamento opcional, fixture sintético e seus checks específicos. Não há modelo de segmentação a instalar nem aviso de indisponibilidade na interface.

ONNX Runtime e PaddleOCR continuam necessários para reconhecimento de texto e permanecem no pacote. Campos antigos de sessão referentes à segmentação são ignorados na migração. O histórico Git documenta a integração anterior; as instruções atuais estão no [guia](GUIA_DE_USO.md).

Há um [experimento local de treinamento e avaliação](../tools/model_training/README.md)
para uma nova saída de segmentação de preenchimentos neutros. Ele preserva as
sete saídas do modelo original e compara a candidata com o render atual. As
ferramentas não instalam o modelo no app nem alteram os pacotes publicados.
Pesos e evidências derivados dos documentos internos ficam fora do Git.

As rodadas adicionais separam telas inéditas das já usadas e auditam repetições
de layout antes do treino. A candidata pode ampliar a cabeça de preenchimentos,
normalizar características usando apenas o treino e dar peso adicional aos
exemplos difíceis. O teste final exige modelo, política, dados e pré-processamento
congelados, comparação com a candidata anterior e o render atual, inspeção visual
e preservação das máscaras no PNG final. Um ganho restrito aos preenchimentos
anotados não significa melhoria do OCR nem validação de todos os pixels.

O [resultado da validação ampliada da candidata v12](AVALIACAO_SEGMENTACAO_RESIDUAL.md)
registra o ganho observado, as regressões concluídas e os limites da evidência.

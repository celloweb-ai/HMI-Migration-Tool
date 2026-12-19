# Segmentação opcional — retirada em 4.1.3

A integração de segmentação foi removida a pedido do produto: código de inferência/contrato/cache, preferências, instalador, provisionamento opcional, fixture sintético e seus checks específicos. Não há modelo de segmentação a instalar nem aviso de indisponibilidade na interface.

ONNX Runtime e PaddleOCR continuam necessários para reconhecimento de texto e permanecem no pacote. Campos antigos de sessão referentes à segmentação são ignorados na migração. O histórico Git documenta a integração anterior; as instruções atuais estão no [guia](GUIA_DE_USO.md).

Há um [experimento local de treinamento e avaliação](../tools/model_training/README.md)
para uma nova saída de segmentação de preenchimentos neutros. Ele preserva as
sete saídas do modelo original e compara a candidata com o render atual. As
ferramentas não instalam o modelo no app nem alteram os pacotes publicados.
Pesos e evidências derivados dos documentos internos ficam fora do Git.

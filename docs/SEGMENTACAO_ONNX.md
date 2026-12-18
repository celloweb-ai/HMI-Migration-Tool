# Segmentação opcional — retirada em 4.1.3

A integração de segmentação foi removida a pedido do produto: código de inferência/contrato/cache, preferências, instalador, provisionamento opcional, fixture sintético e seus checks específicos. Não há modelo de segmentação a instalar nem aviso de indisponibilidade na interface.

ONNX Runtime e PaddleOCR continuam necessários para reconhecimento de texto e permanecem no pacote. Campos antigos de sessão referentes à segmentação são ignorados na migração. O histórico Git documenta a integração anterior; as instruções atuais estão no [guia](GUIA_DE_USO.md).

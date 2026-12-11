# Refatoração 4.0 — execução em andamento

O pedido reúne F01–F30 e N1–N37. As seis frentes são implementadas em commits separados, com verificações antes da distribuição final. Não há declaração de conclusão enquanto os caminhos de saída, segurança, geometria, OCR e empacotamento não forem validados.

## Escopo

1. Neutralidade de fontes e assets; contrato opcional declarativo.
2. Preservação explícita de selos e limites de segurança.
3. ZIP somente de imagens, resoluções tipadas e inventários separados.
4. Geometria comum, fidelidade de pixels, cor e ingestão.
5. OCR único multilíngue, deskew independente, batching e privacidade.
6. Robustez, modularidade, UI, templates e aceitação.

O N16 foi esclarecido como limite de escopo já coerente: não adicionar importação WebP/GIF/EMF/WMF. Os outros 66 achados seguem em implementação/validação.

## Publicação

O gate de neutralidade cobre a árvore atual e o pacote novo. Ele não reescreve commits anteriores nem remove tags, releases ou artefatos históricos. Uma limpeza histórica deve preservar uma cópia privada e tratar esses canais explicitamente.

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

## Segurança implementada

O padrão preserva selos PSD/HIPPS/ESD, rótulos estáticos e limites L/LL/H/HH. A opção explícita de neutralização muda a cor sem apagar o identificador e registra a ação na revisão. Uma previsão ONNX de modo/alarme exige confirmação semântica independente para autorizar remoção. A passagem geométrica que apagava limites não reconhecidos foi retirada.

ASUO e MSUO são reconhecidos como textos distintos, sem conversão automática entre eles. Não foi encontrada fonte primária suficiente para declarar uma nomenclatura universal do fabricante. A exportação separada de inventário, inclusive esses registros e suas coordenadas finais, continua pendente na terceira frente.

Validação local desta frente: Clippy e 123 testes comuns aprovados; seis testes opcionais não executados nesta rodada.

## Publicação

O gate de neutralidade cobre a árvore atual e o pacote novo. Ele não reescreve commits anteriores nem remove tags, releases ou artefatos históricos. Uma limpeza histórica deve preservar uma cópia privada e tratar esses canais explicitamente.

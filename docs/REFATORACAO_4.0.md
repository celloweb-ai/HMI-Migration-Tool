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

ASUO e MSUO são reconhecidos como textos distintos, sem conversão automática entre eles. Não foi encontrada fonte primária suficiente para declarar uma nomenclatura universal do fabricante. Selos e limites reconhecidos podem ser registrados no inventário separado com suas coordenadas finais.

Validação local desta frente: Clippy e 123 testes comuns aprovados; seis testes opcionais não executados nesta rodada.

## Fidelidade e geometria implementadas

Prévia e exportação compartilham o processamento da imagem final, usando a mesma carga nativa que o OCR. O recorte de barras ocorre antes da limpeza e mantém o título do processo; a rotação expande o canvas. A geometria resultante também transforma as proteções do QA. O pós-processamento foi separado em módulo próprio, sem Real-ESRGAN ou nitidez automática; cinza fica restrito à opção monocromática e a uniformização do fundo é a última passagem.

A ingestão converte perfis ICC RGB/cinza para sRGB e aplica recorte, espelhamento e rotação por ocorrência de figura DOCX. A paleta monocromática respeita o fundo escolhido, incluindo Silver, ISA-101 e escuro. Restam a revisão completa dos limiares geométricos dos detectores legados, o benchmark do novo OCR e a aceitação visual do pacote final. As capturas de ajuda serão regeneradas após estabilizar a interface.

## Outputs e inventário implementados

O ZIP contém exclusivamente imagens PNG (padrão) ou JPG. As cinco resoluções são tipadas; sessões antigas com o índice 8K migram explicitamente para PI Vision. O tamanho do JPG não é limitado artificialmente. Placeholders neutros opcionais respeitam as regiões numéricas confirmadas e as proteções estáticas.

A etapa 3 exporta/importa CSV UTF-8, XLSX e JSON separadamente. O inventário usa a geometria final e guarda metadados para converter edições de volta à origem; rejeita outra revisão da imagem, coordenadas conflitantes e linhas duplicadas. O processo valida todas as linhas antes de aplicar mudanças. Os cinco arquivos em `templates/` têm teste de desserialização.

Validação local acumulada após esta frente: Clippy e 133 testes comuns aprovados. Ainda faltam o benchmark OCR, testes opcionais, auditorias, pacote e CI finais.

## Publicação

O gate de neutralidade cobre a árvore atual e o pacote novo. Ele não reescreve commits anteriores nem remove tags, releases ou artefatos históricos. Uma limpeza histórica deve preservar uma cópia privada e tratar esses canais explicitamente.

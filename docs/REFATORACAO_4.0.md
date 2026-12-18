# Refatoração 4.0 — implementação e verificação

> Registro da rodada anterior. O fluxo e as decisões de produto vigentes estão em [Fluxo e fidelidade 4.1.2](FLUXO_E_FIDELIDADE_4.1.2.md) e [Guia de uso](GUIA_DE_USO.md).

O pedido reúne F01–F30 e N1–N37. As seis frentes foram implementadas em commits separados, com verificações dos caminhos de saída, segurança, geometria, OCR e empacotamento. [Validação 4.0](VALIDACAO_4.0.md) registra as evidências e os limites desta rodada.

## Escopo

1. Neutralidade de fontes e assets; contrato opcional declarativo.
2. Preservação explícita de selos e limites de segurança.
3. ZIP somente de imagens, resoluções tipadas e inventários separados.
4. Geometria comum, fidelidade de pixels, cor e ingestão.
5. OCR único multilíngue, deskew independente, batching e privacidade.
6. Robustez, modularidade, UI, templates e aceitação.

O N16 foi esclarecido como limite de escopo já coerente: não adicionar importação WebP/GIF/EMF/WMF. O N37 é tratado conservadoramente: ambas as grafias ASUO/MSUO são preservadas, sem inventar uma equivalência. A retirada dos assets da árvore atual não constitui purga do histórico público; essa fronteira de N25/N30 está descrita em Publicação.

| Frente | Achados cobertos |
|---|---|
| Neutralidade e contrato | F01, F02, N20, N21, N22, N25, N26, N30, N32, N34 |
| Segurança | F03, F04, F05, F06, N27, N37 |
| Imagens e inventários | F25, F26, F27, N5 |
| Fidelidade e geometria | F07, F08, F09, F28, F29, N1, N2, N3, N6, N8, N9, N11, N12, N35 |
| OCR e recursos | F11, F12, F13, F14, N10, N13, N15, N17, N23, N28, N29 |
| Robustez e distribuição | F10, F15, F16, F17, F18, F19, F20, F21, F22, F23, F24, F30, N4, N7, N14, N18, N19, N24, N31, N33, N36 |
| Escopo de importação mantido | N16 |

## Segurança implementada

O padrão preserva selos PSD/HIPPS/ESD, rótulos estáticos e limites L/LL/H/HH. A opção explícita de neutralização muda a cor sem apagar o identificador e registra a ação na revisão. Uma previsão ONNX de modo/alarme exige confirmação semântica independente para autorizar remoção. A passagem geométrica que apagava limites não reconhecidos foi retirada.

ASUO e MSUO são reconhecidos como textos distintos, sem conversão automática entre eles. Não foi encontrada fonte primária suficiente para declarar uma nomenclatura universal do fabricante. Selos e limites reconhecidos podem ser registrados no inventário separado com suas coordenadas finais.

Há regressões para preservação de selos e limites, precedência das decisões manuais e registro explícito de neutralização.

## Fidelidade e geometria implementadas

Prévia e exportação compartilham o processamento da imagem final, usando a mesma carga nativa que o OCR. O recorte de barras ocorre antes da limpeza e mantém o título do processo; a rotação expande o canvas. A geometria resultante também transforma as proteções do QA. O pós-processamento foi separado em módulo próprio, sem Real-ESRGAN ou nitidez automática; cinza fica restrito à opção monocromática e a uniformização do fundo é a última passagem.

A ingestão converte perfis ICC RGB/cinza para sRGB e aplica recorte, espelhamento e rotação por ocorrência de figura DOCX. A paleta monocromática respeita o fundo escolhido, incluindo Silver, ISA-101 e escuro. Area Filter, bordas, alertas, status e níveis usam escala de tela/glifo; a análise de tons neutros acompanha o fundo real. Testes cobrem temas claros/escuros e escala duplicada. A uniformidade de um canvas escuro não pode ser confundida com barra de sistema. Títulos longos têm preservação geométrica quando o OCR não encontra a linha inteira; baselines de unidades/rótulos não autorizam tratar dígitos como tubos. As capturas da ajuda foram regeneradas e a imagem real foi conferida.

## Outputs e inventário implementados

O ZIP contém exclusivamente imagens PNG (padrão) ou JPG. As cinco resoluções são tipadas; sessões antigas com o índice 8K migram explicitamente para PI Vision. O tamanho do JPG não é limitado artificialmente. Placeholders neutros opcionais respeitam as regiões numéricas confirmadas e as proteções estáticas.

A etapa 3 exporta/importa CSV UTF-8, XLSX e JSON separadamente. O inventário usa a geometria final e guarda metadados para converter edições de volta à origem; rejeita outra revisão da imagem, coordenadas conflitantes e linhas duplicadas. O processo valida todas as linhas antes de aplicar mudanças. Os cinco arquivos em `templates/` têm teste de desserialização.

## OCR e recursos

PP-OCRv6 substitui a cadeia sequencial de três motores. A escolha de detecção/reconhecimento é validada por benchmark de tempo e qualidade; nenhum número é corrigido por substituição especulativa de caracteres. O dicionário multilíngue inclui PT-BR e a normalização trata unidades Unicode como ℃/℉. A detecção usa tiles nativos sobrepostos e a confirmação usa rec-only em lote. Texto PDF tem prioridade; deskew usa visão computacional independente.

CPU e DirectML usam runtimes separados: usar o runtime DirectML como padrão CPU causou regressão e foi descartado. GPU dedicada adequada pode ser selecionada automaticamente; integrada exige teste explícito. O cache SHA-256 inclui origem, motor, idioma, conteúdo dos modelos e versão do pipeline. Há limites para disco/RAM, limpeza explícita e modo somente RAM. Filas de prévias são coalescidas; caches de imagem/segmentação têm limites.

## Robustez e distribuição

Erros ao enviar tarefas ou reconhecer regiões manuais aparecem na interface e liberam o estado de processamento. O worker já se recupera quando desconecta. Sessões antigas usam defaults explícitos e alias de campos; caminhos Windows são serializados sem prefixo verbatim de drive/UNC.

Limpeza de pixels, componentes conectados, filtros, geometria, estado de diagnóstico e caminhos foram extraídos para módulos. A passagem residual redundante que podia sobrescrever limpeza anterior foi retirada. A UI usa paleta do tema, texto contrastante e fontes embutidas.

O empacotador constrói uma árvore nova, confere hashes, dependências DLL, licenças e autoteste antes da publicação local. Pacotes gerados anteriormente são preservados em uma pasta de recuperação. DLLs VC++ ficam apenas na raiz. Licenças remotas são fixadas em commits imutáveis.

Os testes abrangem CLI real, bloqueio de exportação, JPG maior que 2 MB, PDF sintético, DOCX, ICC, templates, geometria, cache/privacidade e regressões visuais determinísticas. Auditorias de dependências, pacote final e CI remoto completam a aceitação.

## Publicação

O gate de neutralidade cobre a árvore atual e o pacote novo. Ele não reescreve commits anteriores nem remove tags, releases ou artefatos históricos. Uma limpeza histórica deve preservar uma cópia privada e tratar esses canais explicitamente.

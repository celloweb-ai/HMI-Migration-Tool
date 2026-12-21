# Referências públicas e melhorias propostas

Pesquisa realizada em 21/12/2026. Comparação documental com o checkout local da branch `fix/trip-indicator-neutralization`. Foram consultados repositórios e documentação oficial; os aplicativos externos não foram instalados nem submetidos aos mesmos ensaios de conversão do HMI Migration Tool.

A recomendação é consolidar a conversão automática e a revisão das exceções. Os exemplos pesquisados cobrem partes do problema: edição de HMI, preparação de páginas, reconhecimento e controle de qualidade. Eles não comprovam, por si, uma conversão fiel de sinóticos legados para o perfil de saída deste app. A pesquisa também não mede participação de mercado ou preferência de operadores.

## Exemplos e aplicação

| Referência | Comportamento documentado | Aplicação no HMI Migration Tool |
| --- | --- | --- |
| [FUXA](https://github.com/frangoteam/FUXA) e [FUXA-SVG-Widgets](https://github.com/frangoteam/FUXA-SVG-Widgets) | HMI com editor visual; componentes reutilizáveis distinguem parâmetros de apresentação, unidades e vínculo com tags. | Organizar internamente as famílias de símbolos e seus estados inativos. O fundo, as leituras retiradas e o inventário devem continuar sendo entregas separadas. |
| [NAPS2](https://github.com/cyanfish/naps2), [OCR](https://www.naps2.com/doc/ocr) | OCR antecipado evita esperar pelo reconhecimento ao salvar. Mudanças nas páginas invalidam o resultado; páginas importadas com texto recebem tratamento próprio. | Preservar a preparação após confirmar recortes e o reaproveitamento por origem/recorte. Uma decisão de limpeza não deve disparar OCR novamente. |
| [ScanTailor Advanced](https://github.com/4lex4/scantailor-advanced) | Preparação por etapas, destaque de páginas discrepantes, navegação entre páginas e preservação de zoom/foco ao trocar visualizações. | Evidenciar telas que precisam de atenção e conservar o ponto observado ao alternar Original/Normalizada. Manter as quatro etapas já definidas para este app. |
| [OCRmyPDF](https://github.com/ocrmypdf/OCRmyPDF), [documentação de processamento](https://ocrmypdf.readthedocs.io/en/latest/cookbook.html#image-processing) | Separa limpeza para reconhecimento da alteração visual final. Documenta possíveis perdas visuais e publica a substituição do arquivo apenas após sucesso. | Reforçar a separação entre imagem preparada para OCR e imagem entregue; manter a publicação atômica do ZIP e o teste de equivalência da prévia. |
| [Docling](https://github.com/docling-project/docling), [modelo de documento](https://docling-project.github.io/docling/concepts/docling_document/), [confiança](https://github.com/docling-project/docling/blob/main/docs/concepts/confidence_scores.md) | Representação comum com tipos, caixas e proveniência; qualidade resumida por página/documento. A documentação informa que a avaliação específica de tabelas ainda não está implementada. | Consolidar as evidências de cada região e apresentar estados compreensíveis. Confiança de OCR não substitui a verificação de números retirados, unidades, contornos ou pixels finais. |
| [CVAT](https://github.com/cvat-ai/cvat), [controle de qualidade](https://docs.cvat.ai/docs/qa-analytics/quality-control/) | Validação com referência conhecida e revisão de conflitos localizados. Parte dos recursos descritos depende da edição Online/Enterprise. | Usar referências aprovadas e localizar a falha visual. A revisão do operador deve permanecer limitada às exceções da tela em foco. |

São padrões observados nesses produtos, não uma norma universal de interface. As propostas abaixo são decisões de engenharia para o app, fundamentadas nessa comparação e nos problemas reproduzidos localmente.

## Prioridades

| Prioridade | Melhoria | Situação no checkout e critério de conclusão |
| --- | --- | --- |
| P0 | Verificar o significado visual do estado inativo | A paleta monocromática final está implementada. Complementar a avaliação por família: um alerta apenas convertido para cinza ainda pode parecer acionado. Exigir interior claro, glifo legível e contorno íntegro nas regiões comprovadas. |
| P0 | Uma única decisão efetiva para cada ocorrência | A fusão, os campos de seletores e as tabelas já recebem correções. Consolidar a precedência entre número, unidade, tag, estado e proteção para impedir caixas concorrentes, como uma leitura completa e seu sufixo. A mesma decisão precisa alimentar limpeza, QA, prévia e exportação. |
| P0 | Exportação previsível e recuperável | O código já grava o ZIP por publicação atômica e inclui PNG, JPG e `Tags.xlsx`. Preservar esses contratos e mostrar qual tela/ocorrência impede a conclusão. Uma falha não pode aparecer como sucesso nem exigir OCR novo das telas válidas. |
| P1 | Pendências com uma próxima ação clara | O escopo local e a navegação anterior/próxima estão implementados nesta branch. Mostrar o problema, a região e a ação cabível; separar erro impeditivo de aviso. Não devolver ao operador escolhas automáticas sobre unidades, MOS ou alarmes. |
| P1 | Estado do processamento visível por tela | Há fila, fases e contadores reais de OCR. Consolidar os estados “Na fila”, “Reconhecendo”, “Preparada”, “Precisa de revisão” e “Falhou”, com tentativa novamente somente do trabalho necessário. A primeira tela pronta deve permanecer utilizável durante o lote. |
| P1 | Catálogo interno de símbolos e testes | Agrupar regras de bombas, válvulas, níveis, placas, comandos e tabelas; cada família deve ter exemplos positivos, proteções e casos de rejeição. Não redesenhar uma letra pela posição na grade. Medir resíduos e danos separadamente em telas reservadas para validação. |
| P2 | Reduzir o tempo até a primeira prévia útil | Já existem cache, prioridade da tela em foco e concorrência limitada. Medir carregamento, OCR inicial, conferências locais, limpeza, modelo e exportação antes de otimizar. Comparar tempo de primeira tela, tempo total, memória e chamadas reaproveitadas no mesmo hardware. |
| P2 | Comparação e orientação consistentes | Há comparação, sincronização, atalhos e ajuda. Validar conservação de zoom/foco, visibilidade dos tooltips e retorno sem perda de contexto. Mostrar detalhes técnicos na ajuda/diagnóstico, preservando o espaço da imagem. |

Os estados, a preparação antecipada e a publicação atômica já existentes são bases a preservar. A maior oportunidade é reduzir divergências entre os classificadores e fortalecer os testes de fidelidade; não acrescentar uma coleção de controles de filtro.

## Acessibilidade da sinalização

O texto vermelho de OCR pode continuar acompanhado da barra e dos contadores solicitados. A pulsação deve ser suave, sem apagar o texto ou depender apenas da cor; convém oferecer redução de movimento nas preferências. O [critério WCAG 2.3.1](https://www.w3.org/WAI/WCAG22/Understanding/three-flashes-or-below-threshold.html) estabelece limites de frequência/área para flashes e trata especificamente flashes vermelhos. Trata-se de uma referência de projeto, não de uma certificação de conformidade deste aplicativo desktop.

## Sequência recomendada

1. Concluir as correções visuais e comprovar a retirada das leituras sem dano às unidades, tags e contornos. Incluir tabelas, seletores, placas e estados preenchidos.
2. Reunir a política efetiva em um plano de transformação por ocorrência. Preservar sessões antigas e invalidar somente as dependências alteradas.
3. Testar a revisão com tarefas completas: importar, delimitar, acompanhar a primeira tela, resolver uma exceção, desfazer, retomar e exportar.
4. Otimizar os estágios que as medições identificarem como dominantes, mantendo o mesmo conjunto de referência e os mesmos critérios de fidelidade.

A pesquisa não propõe restaurar ferramentas removidas, ampliar os formatos de saída ou integrar servidores de supervisão. A saída continua no perfil do app, com unidades e identificadores estáticos preservados, estados inativos normalizados e inventário em Excel. Nenhuma biblioteca ou código dos projetos citados foi incorporado por esta pesquisa.

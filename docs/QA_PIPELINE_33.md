# Pipeline 33 — fundos para o AVEVA PI Vision

A especificação HMI G18, revisão AB1, orienta a conferência visual. As páginas citadas correspondem às páginas dos PDFs. A normalização segue o plano v4.1.7. Os PDFs J25 registram a operação em um instante. O objetivo é deixar o fundo pronto para que a equipe insira manualmente os dados dinâmicos no PI Vision. Uma indicação em repouso ainda pode representar dado real. Deixar o espaço vazio evita atribuir ao equipamento um estado operacional fictício.

## Como classificar

- **Em repouso**, o fundo mantém geometria, tubulações, contornos, escalas fixas, identificação, unidades, instruções e legendas. Nos diagramas de componentes do G18, S identifica partes estáticas e D identifica partes dinâmicas. A ilustração *Static* exemplifica o objeto no editor e pode conter números, símbolos e perfis fictícios. Para obter o fundo, retirar também esses exemplos dos campos de dados.
- **Com dados** inclui leituras, saídas, estados, modos, limites vinculados e preenchimentos proporcionais. Valor zero, indicação *Normal* e último valor válido continuam sendo dados. Preservar no registro de reconhecimento o dado de origem e seu vínculo com o instrumento.
- **Ativado** exige evidência específica do componente, como ícone de alarme, indicação de override ou realce de modo divergente. Uma imagem fixa não permite observar intermitência. Manter sob revisão os casos em que legenda e sinal sejam indistinguíveis.

## Evidências e limites da interpretação

| Elemento | Critério do G18 |
|---|---|
| Válvulas e bombas | P. 98, §7.1.1.1. O símbolo em transporte usa a cor da linha para válvula aberta ou bomba em marcha. Sem transporte usa o fundo para fechada ou parada. Duas cores podem indicar movimento. Preservar corpo e contorno ao retirar a informação de estado. Pp. 144–145, 155, 158–159 e 163–164 distinguem saída de controle, posição, falha, disponibilidade e comando local/remoto. O exemplo OP ≤ 5 para fechamento pertence ao modelo da p. 144. |
| Desenergização | Pp. 194 e 197 mostram comandos de fechamento opostos para BDV e SDV. A p. 194 repete os retornos de *Valve Open* e *Fail to Open*, o que impede uma regra automática por essa tabela. Pp. 190 e 314/318 exemplificam polaridades opostas de estado normal. Cor, bit 0, FC, FO, FL e ausência de dado são insuficientes para concluir o estado elétrico. |
| Modos, alarmes e qualidade | Pp. 99–100, 103–112 e 140–141. No campo de modo M/A/C/B indicam MAN/AUTO/CAS/BCAS. Fundo invertido indica desvio do modo normal configurado. HH/H/L/LL identificam condições de alarme no campo correspondente. BAD, alarme desabilitado (D), ponto inativo e erro de comunicação são condições distintas. Retirar do fundo apenas a sinalização dinâmica, sem substituir dados inválidos por zero. |
| Limites e MOS | Pp. 187–188. No indicador SIS integrado, D1 e D5 são valores de disparo HH e LL, D6 é a leitura e D7/D9 indicam MOS. S1/S2 identificam o ponto e S3 a unidade. A apresentação inativa ainda mostra caixas MOS. Preservar a moldura inteira, inclusive a borda superior, e retirar realces e contagem. Pp. 250–252. Nos objetos dedicados de causa e efeito, MOS e ASUO ficam ocultos quando inativos. |

### Regras comuns a todas as páginas

- Identifique o campo pela função, pela forma e pelos vizinhos. O nome do PDF, a página, a tag completa e a posição absoluta na tela não selecionam regras. As listas de engenharia e os inventários de referência servem à conferência externa.
- Na preparação para o PI Vision, mantenha as siglas MOS, ASUO e MSUO impressas na fonte. Preserve as quatro bordas da placa. Neutralize o fundo e o realce quando a forma confirmar o compartimento. Retire a contagem variável. Essa escolha do projeto não atribui um estado de funcionamento ao ponto. Não crie placas ausentes.
- Distinga os contatos de retorno dos comandos. Conserve textos de engenharia, inclusive notas de ajuste, instruções, escalas e reservas FUTURE comprovadamente fixas. Encaminhe funções duvidosas para revisão. Os nomes dos estados na legenda não indicam ativação.
- Uma decisão local sobre um componente de cor é aplicada após os passes comuns. Ela não desativa a análise de outros componentes. A identidade do componente inclui os pixels, a geometria e a versão.

## Indicações L, LL, H e HH

O G18 distingue o tipo de alarme do seu símbolo de prioridade. Veja a disposição nas páginas 132, 137 e 187. O tipo do alarme pode aparecer com diferentes cores de prioridade. A regra vigente preserva as letras da origem inclusive nas indicações ativas e substitui a diretriz anterior de apagá-las.

| Marca | Indicação no campo de alarme | Ação no fundo |
|---|---|---|
| L | Baixo | Preservar L |
| LL | Muito baixo | Preservar LL |
| H | Alto | Preservar H |
| HH | Muito alto | Preservar HH |

O detector procura uma tag de medição, uma leitura identificada dentro do visor, a moldura e o símbolo de prioridade. Nas indicações secundárias previstas no G18, pp. 105–106, também pode conferir um texto de alarme já reconhecido junto a um visor rebaixado, a tag, a unidade, o valor ou modo e a forma dos traços. No espaço ao lado do visor confere o traçado, a posição e a quantidade de letras. Uma pequena interrupção na moldura é aceita quando a própria fonte mostra uma linha de sinal passando por ela. A limpeza trabalha só na caixa da indicação. A classificação `ActiveAlarm` permite distinguir essas ocorrências no relatório. A verificação geométrica também pode encontrar uma indicação que passou despercebida pelo reconhecedor de texto.

Os limites impressos e as anotações registradas como `Alarm` permanecem. O mesmo vale para uma unidade L, uma legenda, um elemento protegido ou uma correção manual. Se a moldura não for reconhecida, se faltar a evidência de ativação, ou se houver sobreposição ambígua, conferir o original e o fundo. Esses controles não comprovam que toda letra preservada seja estática.

## O que o aplicativo verifica

- A sessão usa a versão 33. O detector pode reutilizar a detecção v30 quando a origem, o recorte e os modelos correspondem. As decisões de contexto são refeitas. A revisão humana e a proteção das regiões continuam válidas.
- Para o indicador de medição com SUO, o padrão reconhecido exige a combinação de tag, campos superior e inferior, unidade, modo e moldura. O aplicativo relê os campos e procura uma leitura central que o OCR tenha omitido. A mesma classificação de alarme abrange as quatro siglas, independentemente da presença da placa SUO. Uma leitura confirmada só permite limpar as franjas em uma caixa cercada pelo tom do campo. A ausência desses sinais limita a detecção.
- Confronte o OCR de valores e limites com a engenharia antes de usar a transcrição. O fundo não recebe um valor substituto.
- O preenchimento de perfis exige os seis códigos de fase na disposição prevista, a identificação do transmissor, os textos da legenda, os campos percentuais e a geometria correspondente. O aplicativo distingue áreas de medição de amostras da legenda. Outros arranjos de legenda e perfis parciais precisam de conferência.
- O OCR de placas invertidas e a separação de valores colados às unidades usam novas leituras locais. Uma indicação NORMAL dentro de uma placa é um dado. AUTO e MANUAL alinhados com seletores podem identificar opções fixas. A leitura SET @ junto a BASE LINE, unidade e uma única PCV alinhada é tratada como anotação de projeto. Essa interpretação depende do contexto da figura.
- O controle de preenchimentos mede a geometria de linhas, grades, contornos e placas. A recuperação de uma linha encoberta por um alarme exige continuidade demonstrável nas extremidades. A auditoria de cores usa uma representação compacta para examinar áreas densas. O tamanho de um componente ou a presença de uma cor, isoladamente, não autoriza a remoção.

## Conferência e exportação

1. Compare os recortes J25 com o PNG na resolução final. Verifique campos vazios, legendas, limites impressos, válvulas, contornos e cruzamentos de linhas. Uma sombra, marca de seleção ou enchimento em cinza ainda pode revelar um dado capturado.
2. Consulte o inventário de ocorrências. Um texto reconhecido pode ter divergência de função ou ação. Registre os conflitos com a referência separadamente. Não altere o inventário de base para aumentar a pontuação.
3. Na exportação, os avisos de QA seguem para revisão. Use o PNG como fundo. O JPG é uma cópia com perdas. Os originais, sessões, planilha e relatórios de QA podem conter dados capturados. Não os use como fundos.
4. Para repetir os testes, siga o procedimento de [conferência por documento e área](QA_PIPELINE_32.md#conferência-externa-reproduzível) com a pasta de evidências `qa33`. Consulte [Cobertura do OCR](COBERTURA_OCR.md) e [Revisão e exportação](REVISAO_E_EXPORTACAO.md). A inspeção com inventário parcial só mede as ocorrências listadas. A aprovação de uma amostra não comprova ausência de dados em toda a tela.

### Revisar as quatro siglas em um lote

Depois de executar a inspeção do lote, use Python 3 com Pillow e indique uma pasta de destino nova.

```sh
python tools/qa_alarms.py qa33/casos revisao-alarmes
```

Abra `revisao-alarmes/index.html` no navegador ou filtre `ocorrencias.csv` pela classe e pela ação. O relatório coloca a captura e o PNG lado a lado. A marca azul pode ser ocultada para inspecionar os pixels. O número de pixels escuros é um teste auxiliar. Inclui outros traços que cruzem a mesma caixa. Não cobre ocorrências que os detectores deixaram de localizar. O relatório não altera sessões nem decisões de QA.

O filtro **Só avisos junto a visores** destaca letras preservadas com tinta antes e depois do processamento. Exige uma tag acima do visor e uma unidade alinhada à leitura ou ao modo à esquerda da indicação. Usa a altura do texto como escala local. Esse segundo exame independe das caixas de referência. Ele procura suspeitas entre os textos já detectados e não muda a imagem, o relatório nativo de QA ou a permissão de exportar. A função e a polaridade ainda precisam de confirmação.

### Conferência independente dos pixels

Para verificar também um elemento que o OCR deixou de localizar, compare as áreas anotadas na fonte com o PNG. O comando aceita o mesmo inventário JSON de `--ocr-reference` e usa apenas a geometria, a imagem e a ação esperada. A coluna de QA aparece para cruzamento. A medição independe do resultado desse QA e da lista de detecções.

```sh
python tools/qa_pixels.py qa33/casos qa33/referencias conferencia-pixels.csv
```

A execução requer Pillow e um destino novo. Ela valida a página, as dimensões e o SHA-256 RGB do recorte original. Projeta as áreas conhecidas no encaixe de saída e considera o deslocamento de título. Recorte parcial, rotação, função ambígua do título, contraste insuficiente e provável polaridade inversa exigem conferência.

Para texto escuro sobre fundo claro, a máscara usa luminância inferior a 128. Uma área a limpar gera aviso se algum pixel ficar abaixo de 160. Uma área a preservar gera aviso quando o número de pixels escuros coincidentes é inferior a 95% da maior das duas contagens. A caixa pode incluir também uma linha, borda ou símbolo vizinho. Um resultado sem indício se limita ao contraste e à posição. A conferência semântica, as áreas sem referência e as conexões de processo continuam separadas. O comando só escreve o CSV.

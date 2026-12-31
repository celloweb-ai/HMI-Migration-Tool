# Como medir a cobertura do OCR

O pipeline 41 aplica as mesmas regras gerais de normalização às telas, com base nas evidências da imagem. O processamento funciona sem inventário e sem referências por página. No relatório `quality.json`, confira `pipeline_version` na raiz. Esse campo identifica a normalização usada na inspeção. A revisão de reconhecimento da página pode ser diferente.

Uma tela pode parecer limpa e ainda conter um valor esquecido. Para aferir a cobertura, pode-se comparar o resultado a uma lista externa de ocorrências esperadas. Essa conferência complementar acontece depois da análise. A lista não fornece palavras ao reconhecedor, não define as remoções e não altera a imagem. A medição cobre apenas as ocorrências anotadas.

## Critérios usados na leitura

Consulte o padrão de engenharia da instalação para identificar a função de cada campo. Os critérios abaixo orientam a conferência de uma tela.

- Diferencie a identificação do instrumento, o valor e a unidade. Uma linha de valor pode levar à busca da identificação ausente. O programa só recupera a tag quando as leituras do recorte concordam. O valor e a unidade precisam de evidências separadas.
- O modo de controle exige contexto de instrumento. Em um controlador de vazão com três linhas, a unidade pode aparecer abaixo do modo. A letra M num símbolo de motor com ligação externa tem outra função.
- Diferencie estados, temporizadores e inibições. O programa confere a moldura do campo e procura a mesma palavra em outra leitura. Uma descrição lateral pode ter o mesmo texto de um estado. A ferramenta preserva a caixa de MOS, inclusive a borda superior.
- Legendas de contagem de MOS têm uma segunda leitura com margens maiores e contraste diferente. As duas versões precisam concordar. A imagem de saída usa os pixels de origem.

Para medir a cobertura de um recorte, anote os textos e as ações previstas para esse recorte. O programa também executa verificações visuais separadas, como continuidade de linhas, cor residual e preservação de contornos.

## Preparar uma referência

1. Inspecione o arquivo em uma pasta nova. Por exemplo, execute `hmi-migration-tool --inspect inicial --page 20 entrada.pdf`. Se usar uma sessão, passe o arquivo `.pivision` como entrada e indique a posição da tela na sessão, contando a partir de 1. Para medir o OCR automático use uma sessão sem edições manuais.
2. Obtenha `source_page`, `dimensions` e `crop_rgb_sha256` em `inicial/quality.json` no objeto `ocr_coverage`. O número de página para PDF corresponde ao arquivo original. O hash usa os bytes RGB do recorte, da esquerda para a direita e de cima para baixo.
3. Confira `original-crop.png`, o desenho de engenharia e, quando disponível, a lista de pontos. Anote cada ocorrência separadamente, inclusive repetições. Evite copiar a lista de detecções do programa, pois isso omitiria justamente o que ele deixou de encontrar.
4. Defina `scope` como `sample` para uma parte da tela. Use `full` somente depois de conferir todo o conteúdo textual necessário à normalização, incluindo todos os textos que devem ser removidos e os que precisam ser preservados. Delimite previamente a área útil e registre as exclusões, como controles da estação fora da sinótica.
5. Rode `hmi-migration-tool --inspect conferencia --page 20 --ocr-reference referencia.json entrada.pdf`. O arquivo e o recorte devem ser os mesmos. Qualquer divergência na identidade invalida a referência.

O exemplo abaixo usa dados fictícios. Substitua a página, as dimensões, o hash e os elementos pelos dados da sua tela.

```json
{
  "source_page": 20,
  "dimensions": [1600, 900],
  "crop_rgb_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
  "scope": "sample",
  "elements": [
    {"id": "tag-1", "text": "PI-1000-01", "kind": "Tag", "box_px": [400, 120, 545, 144], "remove": false},
    {"id": "pv-1", "text": "12.3", "kind": "Value", "box_px": [408, 155, 468, 181], "remove": true},
    {"id": "unidade-1", "text": "Barg", "kind": "Unit", "box_px": [475, 155, 533, 181], "remove": false},
    {"id": "limite-1", "text": "LL", "kind": "Alarm", "box_px": [538, 155, 565, 181], "remove": false},
    {"id": "limite-2", "text": "H", "kind": "ActiveAlarm", "box_px": [538, 185, 553, 211], "remove": false}
  ]
}
```

Cada `id` deve ser único. A caixa `box_px` contém os limites esquerdo, superior, direito e inferior em pixels de `original-crop.png`, excluindo o limite direito e o inferior. Use as classes `Label`, `Tag`, `Value`, `Unit`, `Status`, `Alarm`, `ActiveAlarm`, `Interlock` ou `Protect`. O arquivo aceita de 1 a 4.096 ocorrências e até 4 MiB.

Para L, LL, H e HH, use `Alarm` quando o limite estiver impresso e `ActiveAlarm` quando o indicador estiver ativo na captura. Nos dois casos, marque `remove` como `false`. Esses dois papéis são equivalentes somente na conferência de um limite com preservação demonstrada. A comparação de letras de limite aceita variações de maiúsculas e minúsculas. O litro continua sendo `Unit`.

## Interpretar a inspeção

A correspondência exige texto igual, classe compatível e a mesma ação. Exceto nos limites descritos acima, só os espaços nas extremidades do texto são ignorados. A classe pode coincidir com a da região original ou com a identificada na normalização. Cada caixa deve conter o centro da outra e a área de interseção dividida pela área de união deve ser pelo menos 0,35. Uma região manual, pendente, bloqueada ou ambígua não comprova a leitura. Duas ocorrências não podem aproveitar a mesma detecção.

Para conferir uma região, procure seu identificador em `applied_actions` e compare com `qa_gate.occurrences`. Um estado reconhecido inicialmente como rótulo pode ser identificado pela geometria do campo e removido na normalização.

| Campos | Como interpretar |
| --- | --- |
| `source_kind`, `requested_remove` | Classe e solicitação de remoção registradas na região. |
| `kind`, `policy_action`, `remove` | Classificação e ação usadas na aferição. Se faltar prova visual, `remove` pode refletir apenas a ação prevista. |
| `proof`, `unverified` | `cleared` confirma a retirada e `preserved` confirma a preservação. Com `unverified: true`, compare o recorte original e o PNG antes de concluir. |
| `reclassified_from` | Quando preenchido, registra a decisão anterior à reclassificação automática. |

- `ocr_coverage.matched` e `required` dão a contagem. Sem inventário, o total esperado e `all_required_matched` ficam nulos. Nesse caso a cobertura é desconhecida.
- `missing_or_conflicting` mostra o elemento esperado, o motivo da divergência e os identificadores próximos para conferência. Em inventário completo, `unexpected_removals` aponta também regiões selecionadas para remoção sem correspondência.
- `excluded_navigation` lista os controles de estação comprovadamente removidos na barra de navegação. Eles dispensam referência de engenharia. Uma remoção dentro da sinótica continua sujeita à conferência.
- `unchanged_fragment` comprova a identidade visual de um fragmento sem atestar o texto reconhecido. Esse resultado e `verified_symbol` não podem comprovar uma unidade ou um limite de alarme da referência.
- `lost_alarm` indica perda de traços em um limite de alarme e bloqueia a exportação. A perda comprovada de uma unidade gera `lost_unit`. A verificação mede também traços parciais em A, V e %.
- `full_coverage` só pode ser verdadeiro para um inventário completo, com todas as ocorrências confirmadas e nenhuma remoção extra. A ferramenta confia no escopo declarado pelo responsável pelo inventário.
- `material_unverified` lista identificadores sem confirmação visual suficiente. Mesmo com `full_coverage: true`, uma ocorrência inconclusiva nessa lista impede confirmar a normalização.
- `normalization_verified` exige `inspection_passed: true`, `full_coverage: true` e `material_unverified` vazio. Um resultado favorável vale para o recorte, a referência e a configuração conferidos.

A inspeção retorna erro em caso de divergência com a referência. O ZIP pode incluir telas com avisos. Uma remoção numérica insegura ou dano comprovado à unidade, ao contorno estático ou aos pixels protegidos bloqueia a exportação. Corrija também falhas técnicas, como uma origem ausente ou um destino ocupado. Consulte [Revisão e exportação](REVISAO_E_EXPORTACAO.md).

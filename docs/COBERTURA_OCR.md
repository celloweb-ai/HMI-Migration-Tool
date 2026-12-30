# Como medir a cobertura do OCR

O pipeline 38 aplica as mesmas regras gerais de reconhecimento e normalização às telas, com base nas evidências da imagem. O processamento funciona sem inventário e sem referências por página.

Uma tela pode parecer limpa e ainda conter um valor esquecido. Para aferir a cobertura, pode-se comparar o resultado a uma lista externa de ocorrências esperadas. Essa conferência complementar acontece depois da análise. A lista não fornece palavras ao reconhecedor, não define as remoções e não altera a imagem. A medição cobre apenas as ocorrências anotadas.

## Critérios usados na leitura

Consulte o padrão de engenharia da instalação para identificar a função de cada campo. Os critérios abaixo orientam a conferência de uma tela.

- Diferencie a identificação do instrumento, o valor e a unidade. Uma linha de valor pode levar à busca da identificação ausente. O programa só recupera a tag quando as leituras do recorte concordam. O valor e a unidade precisam de evidências separadas.
- O modo de controle exige contexto de instrumento. Em um controlador de vazão com três linhas, a unidade pode aparecer abaixo do modo. A letra M num símbolo de motor com ligação externa tem outra função.
- Diferencie estados, temporizadores e inibições. O programa confere a moldura do campo e procura a mesma palavra em outra leitura. Uma descrição lateral pode ter o mesmo texto de um estado. A ferramenta preserva a caixa de MOS, inclusive a borda superior.
- Legendas de contagem de MOS têm uma segunda leitura com margens maiores e contraste diferente. As duas versões precisam concordar. A imagem de saída usa os pixels de origem.

O padrão descreve a estrutura dos gráficos. Cada tela exige uma lista própria dos textos e das ações previstas. O programa também executa verificações visuais separadas, como continuidade de linhas, cor residual e preservação de contornos.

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
    {"id": "unidade-1", "text": "Barg", "kind": "Unit", "box_px": [475, 155, 533, 181], "remove": false}
  ]
}
```

Cada `id` deve ser único. A caixa `box_px` contém os limites esquerdo, superior, direito e inferior em pixels de `original-crop.png`, excluindo o limite direito e o inferior. Use as classes `Label`, `Tag`, `Value`, `Unit`, `Status`, `Alarm`, `Interlock` ou `Protect`. O arquivo aceita de 1 a 4.096 ocorrências e até 4 MiB.

## Interpretar a inspeção

A correspondência exige o mesmo texto, classe e ação. Só os espaços nas extremidades do texto são ignorados. Cada caixa deve conter o centro da outra e a área de interseção dividida pela área de união deve ser pelo menos 0,35. Uma região manual, pendente ou ambígua não comprova a leitura. Duas ocorrências não podem aproveitar a mesma detecção.

- `ocr_coverage.matched` e `required` dão a contagem. Sem inventário, o total esperado e `all_required_matched` ficam nulos. Nesse caso a cobertura é desconhecida.
- `missing_or_conflicting` mostra o elemento esperado, o motivo da divergência e os identificadores próximos para conferência. Em inventário completo, `unexpected_removals` aponta também regiões selecionadas para remoção sem correspondência.
- `full_coverage` só pode ser verdadeiro para um inventário completo, com todas as ocorrências confirmadas e nenhuma remoção extra. A ferramenta confia no escopo declarado pelo responsável pelo inventário.
- `normalization_verified` exige cobertura completa e aprovação da inspeção, incluindo QA de imagem e pendências regionais. Um resultado favorável vale para o recorte, o inventário e a configuração conferidos.

A inspeção retorna código de erro se houver divergências. A exportação mantém os avisos e permite gerar o ZIP. Uma falha técnica, como um arquivo de origem ausente ou um destino ocupado, exige correção. Consulte [Revisão e exportação](REVISAO_E_EXPORTACAO.md).

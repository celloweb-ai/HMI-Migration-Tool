> Registro do checkout auditado. Consulte as [correções da 4.1.3](CORRECOES_AUDITORIA_4.1.3.md) para o estágio atual.

# Auditoria tripla — HMI Migration Tool 4.1.2

Checkout auditado: `fix/conversion-quality-p97`, commit **197ef82f3c31866935d47262e7e10fad556a6aac**, pipeline 14. Data: 18/12/2026.

## Resultado e critério

Foram consolidados **21 achados distintos: 5 de prioridade alta (P1), 14 de prioridade média (P2) e 2 de prioridade baixa (P3)**. Não foi confirmado um achado P0. As três passagens examinaram o mesmo checkout, sem aplicar correções entre elas. Casos que compartilham a mesma causa foram reunidos: a troca de identidade de seleção e de inventário, por exemplo, aparece em um único achado.

Os cinco primeiros achados devem preceder novas simplificações da interface: permitem publicar uma conversão sem a revisão exigida, deixar uma remoção solicitada sem bloqueio, substituir uma proteção ou alterar involuntariamente a geometria de uma máscara. Os gargalos de disponibilidade ONNX e de identificação de arquivos vêm a seguir.

**P1** indica risco de resultado/revisão incorretos ou perda de uma proteção. **P2** indica defeito funcional condicionado, recuperação incompleta, integração vulnerável ou custo relevante de uso. **P3** indica manutenção/documentação, sem dano funcional demonstrado. Prioridade não equivale a uma vulnerabilidade explorada.

## Como as três passagens foram realizadas

| Passagem | Percurso e foco | Evidência produzida |
|---|---|---|
| 1 — integridade | Selecionar, delimitar, revisar e exportar; confirmação, decisões manuais, sessão, origem e QA final. | Sondas de estado e exportação real. Confirmados reanálise de origem modificada, QA reprovado publicado, pendência que perde solicitação e divergências de decisões. Um PNG curto demais foi corretamente rejeitado e serviu de controle negativo. |
| 2 — rechecagem e custo | Repetição dos casos anteriores com entradas corrigidas; inventários, rotação, identidade, filas, caches e disponibilidade do modelo. | **18 testes selecionados aprovados**, sendo 17 sondas de auditoria e uma regressão existente. Contadores de bytes e exemplos de inventário reproduziram os efeitos descritos abaixo. |
| 3 — recuperação e integração | Novo replay dos casos anteriores; reparo do modelo, limpeza de cache, escala da revisão, CSV, binário de diagnóstico, empacotamento e documentação. | **23 testes selecionados aprovados**, sendo 22 sondas e uma regressão existente. Também foi executado o `--inspect` do executável de produção e extraído o parser PE real do empacotador para um fixture estrutural. |

As sondas de auditoria afirmam a existência do comportamento defeituoso atual: uma sonda aprovada **não** significa que esse comportamento foi aceito como correto. Elas ficaram numa cópia isolada em `.dev/audit3/checkout`; o código-fonte do checkout principal foi preservado. Não foram usados documentos ou pesos de cliente. Os fixtures são imagens, TIFF, metadados e grafos sintéticos, além dos modelos OCR públicos já disponíveis.

O [CI do SHA auditado](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/50279483374) está aprovado, incluindo Rust/Python, contratos ONNX, auditorias, portátil e instaladores. Os achados mostram lacunas de cenários, não uma falha dessa execução. A repetição local de fmt, Clippy, Python e da suíte padrão está registrada nas evidências ao final.

Na repetição local desta auditoria: **fmt aprovado; Clippy sem avisos; 233 testes unitários aprovados, 12 opcionais ignorados; 1 teste CLI aprovado; 18 testes Python aprovados**. Os testes de auditoria em cópia isolada são contados separadamente.

### Limites da evidência

- Os tempos instrumentados foram obtidos no binário de testes **debug GNU**, não no executável MSVC otimizado. Não constituem SLA nem benchmark de produção. Contagens de bytes, ordem de fila, estados e dimensões são a evidência principal.
- O ensaio de leitura de modelo usa 32 MiB de dados sintéticos com contrato/hash coerentes. Ele mede a validação de disponibilidade; não a inferência ou a qualidade de pesos treinados.
- A falha de dependências PE foi reproduzida no parser com um layout de seções construído para testar a conversão RVA. Não foi constatada DLL ausente no pacote oficial atual.
- O CSV foi verificado como dado exportado. Não foram executadas fórmulas no Excel nem demonstrada execução remota de código.
- Não foram feitos novos ensaios de DirectML/GPU, Windows antigo ou tarefas com operadores. Não há certificação de todos os pixels de documentos reais.

## Índice dos achados

| ID | Prioridade | Achado |
|---|---|---|
| A01 | P1 | Exportação reanalisa uma origem modificada e publica resultado que não foi revisado |
| A02 | P1 | QA final reprovado vira aviso, mas a página continua no ZIP |
| A03 | P1 | Remoção genérica não resolvida perde a solicitação ao virar Pendente |
| A04 | P1 | Índice e retângulo não identificam uma região de forma estável |
| A05 | P1 | Edição de inventário com rotação amplia a máscara involuntariamente |
| A06 | P2 | Disponibilidade ONNX relê e calcula SHA-256 dos pesos na thread da interface |
| A07 | P2 | Cache de 16 assinaturas entra em repetição de hashes em lotes de arquivos distintos |
| A08 | P2 | Separação legada de número/unidade pode mudar a decisão ao reabrir sessão |
| A09 | P2 | Marcação manual e OCR local podem indicar remoção que o estado Keep impede |
| A10 | P2 | Cache de análise do worker não acompanha limpeza nem identidade do reconhecimento |
| A11 | P2 | Chave do motor OCR não distingue conteúdo diferente com tamanho/mtime iguais |
| A12 | P2 | Miniaturas visíveis ficam atrás de toda a fila de preparação |
| A13 | P2 | Importação raster admite arquivo cujo cabeçalho é legível, mas os pixels não |
| A14 | P2 | TIFF de múltiplas páginas é reduzido silenciosamente ao primeiro quadro |
| A15 | P2 | Diagnóstico confunde chave global com suspensão das decisões individuais |
| A16 | P2 | Parser de dependências PE usa um offset de arquivo como tamanho de seção |
| A17 | P2 | CSV preserva prefixos de fórmula em texto não confiável |
| A18 | P2 | Falha ONNX antiga mantém modelo reparado indisponível quando a preferência está desligada |
| A19 | P2 | Associações e estados de revisão têm percursos quadráticos |
| A20 | P3 | Documentação auxiliar está desatualizada e não delimita colunas derivadas |
| A21 | P3 | `load_for_export` mantém um parâmetro e uma distinção que já não utiliza |

## P1 — corrigir primeiro

### A01 — Origem modificada é reanalisada na exportação

**Local:** [export.rs:278](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/export.rs#L278), [export.rs:359](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/export.rs#L359), [worker.rs:607](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/worker.rs#L607), [app_export_ui.rs:278](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_export_ui.rs#L278).

**Causa.** A interface confere a revisão antes de despachar, mas o `Task::Export` não transporta uma versão imutável da revisão aprovada. No backend, `p.needs_ocr()` executa OCR novamente antes da comparação de `analysis_source_version`. Depois dessa reanálise a versão já foi atualizada, e o teste deixa de detectar a divergência em relação ao que o operador revisou.

**Reprodução.** Preparar uma página analisada e com recorte confirmado; alterar seu PNG; executar a tarefa de exportação com o snapshot anterior. A sonda `audit_05` comprovou `needs_ocr=true`, `crop_confirmed=false`, uma nova chamada OCR e **uma página exportada com sucesso**. O ZIP traz aviso para conferir recortes/decisões depois de atualizar OCR, mas a revisão não foi realizada. Na GUI existe uma janela entre o aceite/despacho e a leitura da origem pelo worker.

**Impacto.** O fundo pode representar outra revisão do arquivo. As regiões reconhecidas durante a exportação não são devolvidas para a revisão visual correspondente. O campo `submitted_configuration` também é calculado antes dessa reanálise, usando os vetores de regiões anteriores.

**Correção proposta.** Distinguir exportação de revisão aprovada de uma operação headless que deliberadamente admite análise. A tarefa GUI deve transportar assinaturas aprovadas de origem, recorte, modelo/contrato e política, conferidas antes de OCR/render e antes da publicação. Divergência deve retornar à revisão, não atualizar silenciosamente a análise.

**Aceite.** Alterar imagem ou modelo depois do despacho e antes do worker começar deve impedir a publicação da página/ZIP conforme a política de falhas. Não deve ocorrer novo OCR dentro da exportação GUI de uma revisão pronta.

### A02 — QA final não é um gate de publicação

**Local:** [export.rs:390](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/export.rs#L390), [app_workflow.rs:115](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_workflow.rs#L115).

**Causa.** `processed.qa.passed == false` somente acrescenta `extra_warnings`. O código segue para codificar a imagem, gravá-la e incrementar `exported`. Na validação da revisão, o mesmo estado reprova o avanço.

**Reprodução.** `audit_06` produziu QA final falso, com **706.568 pixels vermelhos residuais** no fixture. Mesmo assim, `exported=1` e o ZIP foi publicado; o motivo ficou apenas em `warnings`.

**Impacto.** Uma divergência encontrada somente no render final não impede a entrega. A API também trata uma imagem reprovada como exportação bem-sucedida. Isso é especialmente relevante ao reconstituir mapas ou diante de mudança/falha entre revisão e saída.

**Correção proposta.** Classificar erros bloqueantes e avisos informativos de QA. Aplicar a mesma política na revisão e no backend de saída. Uma página com erro bloqueante não pode contar como exportada; o comportamento de lote parcial deve ser explícito.

**Aceite.** Injetar um erro bloqueante no QA do render de saída deve impedir que aquela imagem apareça no ZIP e refletir a falha no relatório. Um aviso não bloqueante deve continuar permitido e identificado como tal.

### A03 — Pendente apaga a intenção de uma remoção solicitada

**Local:** [model.rs:486](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/model.rs#L486), [model.rs:224](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/model.rs#L224), [review.rs:147](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/review.rs#L147), [export.rs:155](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/export.rs#L155).

**Causa.** Ao não resolver uma área manual para exatamente uma leitura, `replace_ocr_regions` chama `choose(Pending)`. Essa chamada muda `remove` para falso. `requested_issue`/`issue` procuram solicitações por `remove`/`Remove`; assim, a pendência fica indistinguível de um candidato conservado sem remoção solicitada.

**Reprodução.** Em `audit_01` e `audit_07`, uma área manual solicitada para retirada, sem leitura correspondente, terminou como `Pending/remove=false`. `validate_for_export` retornou lista vazia de bloqueios.

**Impacto.** A revisão pode avançar com a operação solicitada ainda não resolvida. O texto contextual de candidato conservado sem solicitação também não descreve corretamente a origem desse caso.

**Correção proposta.** Representar intenção solicitada e estado de confirmação separadamente. Preservar a solicitação quando a associação for zero/ambígua; somente uma decisão explícita Manter deve removê-la. Candidatos não solicitados podem continuar informativos.

**Aceite.** Área solicitada sem correspondência, ou com duas correspondências possíveis, deve focar a pendência e bloquear avanço. Um candidato duvidoso que nunca foi solicitado para remoção deve continuar não bloqueante.

### A04 — Identidade por índice/retângulo permite trocar o alvo

**Local:** [inventory.rs:453](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/inventory.rs#L453), [app_elements.rs:52](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_elements.rs#L52), [app.rs:2933](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app.rs#L2933).

**Causa.** `region_id` é o índice do vetor. A reimportação valida esse índice e o retângulo original, sem uma identidade persistente da ocorrência. A seleção também considera que índice e retângulo iguais significam a mesma região. A exclusão desloca os índices; caixas sobrepostas podem ter limites exatamente iguais.

**Reprodução.** `audit_08` exportou inventário de Valor e Proteger com o mesmo retângulo, excluiu o Valor e reimportou somente sua linha antiga. A linha foi aceita e **a região Proteger virou Valor**. `audit_13` comprovou que uma seleção também sobrevive apontando para outra região após exclusão com limites iguais.

**Impacto.** Uma edição desatualizada pode remover uma proteção ou alterar outro objeto. Na interface, a próxima ação pode atingir um elemento que o operador não selecionou. As verificações atuais de origem e geometria não impedem esse caso.

**Correção proposta.** Usar identificador estável por região/ocorrência, persistido na sessão e inventário, mais revisão do elemento. Separar posição no vetor de identidade. Excluir ou substituir uma região deve invalidar suas seleções e associações, inclusive quando a caixa coincide.

**Aceite.** Reimportar uma linha antiga após excluir seu alvo deve ser rejeitado. Valor, Unidade e Proteger com caixas iguais precisam manter identidades e seleções independentes.

### A05 — Translação no inventário rotacionado aumenta a máscara

**Local:** [processing/geometry.rs:163](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/processing/geometry.rs#L163), [processing/geometry.rs:228](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/processing/geometry.rs#L228), [inventory.rs:443](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/inventory.rs#L443).

**Causa.** `map_rect` gera uma caixa alinhada aos eixos para conter o retângulo rotacionado. `unmap_rect` aplica outra caixa envolvente aos quatro cantos dessa caixa. Essa operação não inverte as dimensões originais: acrescenta a expansão da rotação duas vezes.

**Reprodução.** Em `audit_09`, com inclinação de 5°, alterar apenas `x += 0.01` no inventário transformou a máscara fonte de `(w=0.2, h=0.04)` para aproximadamente `(w=0.203473, h=0.109459)`: **altura +173,6%**, sem solicitação de redimensionamento.

**Impacto.** Reposicionar uma leitura pode ampliar a área elegível de limpeza e alcançar unidade ou contorno vizinho. Edições repetidas podem acumular expansão. A existência de campos `source_*` evita o problema no round-trip sem alterações, mas não no deslocamento editado.

**Correção proposta.** Inverter centro e dimensões com uma transformação adequada ao contrato de edição, ou conservar o polígono/orientação da região fonte. Uma translação deve preservar dimensões. Não usar a AABB inversa como se fosse o retângulo original.

**Aceite.** Para 0°, ±1°, ±2,5° e ±5°, translação pura deve preservar largura/altura dentro da tolerância de pixel. Testar regiões finas, coordenadas normalizadas/pixels e múltiplas reimportações.

## P2 — funcionamento, recuperação e performance

### A06 — Validação completa do modelo dentro do frame de UI

**Local:** [app_review_ui.rs:157](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_review_ui.rs#L157), [hmi_seg.rs:142](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/hmi_seg.rs#L142), [hmi_seg/contract.rs:152](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/hmi_seg/contract.rs#L152).

Com Ajustes Avançados aberto, `model_available()` chama `Contract::read` durante a construção da UI. Esse método lê o arquivo inteiro e calcula SHA-256. Abrir os detalhes chama `status_label`, que volta a consultar a disponibilidade. O trabalho ocorre mesmo com a preferência ONNX desligada ou depois de uma falha, pois a verificação de `STATUS` vem depois da leitura.

`audit_17` contou **100.663.296 bytes (96 MiB)** lidos/hashados em três verificações de um arquivo de 32 MiB inalterado. O limite aceito de modelo é 512 MiB. O tempo debug não deve ser usado como latência release; o custo integral repetido e a alocação na UI são comprovados.

**Impacto:** consumo de CPU/memória e pausas de interação ao abrir a seção, particularmente com pesos grandes ou armazenamento lento. Os smokes sem modelo não cobrem esse caminho.

**Correção/aceite:** validar contrato, integridade e carregamento em worker; manter estado barato de disponibilidade por revisão forte do arquivo. Repetir frames com modelo inalterado não deve reler pesos nem inicializar ORT. Alteração do modelo deve invalidar esse estado sem perder integridade.

### A07 — Cache de assinatura de arquivo não comporta a varredura do lote

**Local:** [model/source_revision.rs:124](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/model/source_revision.rs#L124), [app_preparation.rs:93](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_preparation.rs#L93), [model.rs:336](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/model.rs#L336).

O cache thread-local comporta 16 arquivos. A preparação percorre as entradas e páginas, consultando versões e aprovações; há nova varredura periódica durante a revisão. Um percurso repetido de mais arquivos do que a capacidade elimina as entradas de que o próximo percurso precisa.

`audit_15` repetiu arquivos já fora da janela inicial de três segundos: com 16 arquivos de 1 MiB, a segunda varredura calculou **zero bytes** de hash; com 17, recalculou **17.825.792 bytes**. No primeiro ensaio debug foram aproximadamente 4,2 ms e 2,39 s, respectivamente. Os bytes são reproduzíveis; os tempos não são uma previsão da aplicação otimizada. Um PDF com várias páginas compartilha o mesmo arquivo e não equivale a esse lote de imagens distintas.

**Impacto:** consultas de estado podem se tornar leitura e SHA-256 de todo o lote na thread da interface, em vez de operações pequenas de metadados.

**Correção/aceite:** coalescer identificação por origem/revisão, usar cache dimensionado para o lote com limite explícito e executar hashes pesados em segundo plano. Uma segunda varredura de 17, 100 e 295 origens estáveis não deve recalcular todo o conteúdo.

### A08 — Separação legada herda a decisão errada para a unidade

**Local:** [app.rs:2834](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app.rs#L2834), [model.rs:353](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/model.rs#L353), [app_elements.rs:218](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_elements.rs#L218).

A ação antiga Separar número e unidade clona a região para criar a unidade e define `remove=false`, mas não limpa um `review_choice=Remove` herdado. A ação nova usa `choose(Keep)` e não sofre a mesma divergência. Na reabertura, `normalize_loaded_session` reaplica `review_choice`, tornando a unidade removível.

`audit_02` reproduziu o estado produzido pela ação antiga e seu round-trip: `Unit/remove=false` passou a `remove=true` na normalização. Não é um teste de clique do botão, e sim da transição de dados correspondente.

**Impacto:** a sessão reaberta pode retirar uma unidade que a UI anterior mantinha. Há duas implementações do mesmo objetivo com regras diferentes.

**Correção/aceite:** compartilhar uma operação de separação e definir explicitamente a decisão de cada parte. Salvar/reabrir, desfazer/refazer e usar qualquer dos pontos de entrada deve preservar a mesma decisão e os mesmos pixels.

### A09 — Marcação/OCR local podem prometer remoção que Keep impede

**Local:** [model.rs:443](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/model.rs#L443), [app.rs:641](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app.rs#L641), [app.rs:684](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app.rs#L684), [processing.rs:551](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/processing.rs#L551).

`match_manual_value_area`, `apply_manual_numeric_patch` e a promoção de uma região escrevem `remove=true/manual=true` diretamente. Um `review_choice=Keep` anterior continua presente, e o render dá prioridade a ele. O caminho do OCR local ainda anuncia que a área foi marcada para remoção.

`audit_03` e `audit_12` chamaram essas operações e obtiveram simultaneamente `remove=true` e `removal_action="preserved"`.

**Impacto:** comando, checkbox/mensagem e imagem divergem; reabrir sessão pode mudar novamente o booleano. O problema é a divergência entre comandos explícitos, não a regra legítima de preservar frente a uma heurística.

**Correção/aceite:** centralizar mudanças de decisão em `choose` ou operação equivalente, definindo quando a ação do operador substitui uma decisão anterior. Marcar, reconhecer e promover uma região devem produzir decisão efetiva, mensagem e persistência coerentes.

### A10 — Cache bruto do worker sobrevive à limpeza de OCR

**Local:** [privacy.rs:58](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/privacy.rs#L58), [worker.rs:232](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/worker.rs#L232), [worker/preparation.rs:40](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/worker/preparation.rs#L40), [model.rs:381](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/model.rs#L381).

Limpar cache incrementa a geração e limpa o cache da biblioteca, mas `AnalysisCache` usa uma chave que não contém essa geração. Uma nova página que precise reconhecer a mesma entrada pode receber o resultado bruto anterior. Além disso, a validade persistida em `Page`/chave de análise não identifica os arquivos/modelos OCR e o dicionário; esse segundo aspecto foi constatado por inspeção das dependências da chave.

`audit_18` reconheceu uma entrada, chamou `clear_ocr` e solicitou a mesma entrada ainda não analisada em outra página: o contador do reconhecedor continuou em **1**, devido ao cache do worker.

**Impacto:** a ação de limpeza não invalida todos os caches automáticos que afetam o reconhecimento; pode reaparecer uma análise que o operador pretendia descartar. Mudanças de reconhecimento também não têm proveniência completa nessa camada.

**Correção/aceite:** incluir geração de limpeza e assinatura/versão do reconhecimento na validade da análise, com notificação ao worker. Preservar decisões explícitas do projeto sem confundi-las com cache. Depois de limpar, uma nova análise obrigatória deve chamar o reconhecedor; mudar somente um filtro posterior deve continuar reutilizando OCR válido.

### A11 — Chave fraca para revisão dos modelos OCR

**Local:** [ocr/engine_cache.rs:9](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/ocr/engine_cache.rs#L9), [ocr/recognition_cache.rs:28](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/ocr/recognition_cache.rs#L28).

`ModelKey` registra raiz, tamanho e mtime. O cache do fingerprint de conteúdo usa essa mesma chave. Trocar bytes mantendo tamanho e restaurando mtime não invalida nem a instância do motor nem o fingerprint que deveria identificar os bytes.

`audit_16` escreveu `old-model`, substituiu por `new-model`, restaurou mtime e obteve chaves iguais. O teste é de identidade de arquivo, não de precisão de dois modelos reais.

**Impacto:** atualização/restauração de arquivos pode continuar usando um motor ou resultados identificados pelos pesos anteriores. A proteção forte já existente para origens não se estende a essa camada.

**Correção/aceite:** identificar revisões com mudança de arquivo forte e hash validado, reutilizado fora do frame da UI. Conteúdo diferente com mesmo tamanho/mtime deve produzir nova chave; conteúdo inalterado deve continuar reutilizando o motor.

### A12 — Preparação do lote passa à frente de miniaturas visíveis

**Local:** [worker.rs:711](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/worker.rs#L711).

O escalonador atende comandos gerais, depois toda a fila `background`, e só então miniaturas visíveis/prefetch. Miniaturas visíveis são solicitadas pelo usuário ao navegar, mas ficaram abaixo de todo o processamento em fundo.

`audit_14` enfileirou dez preparações e uma miniatura visível. A miniatura só foi atendida depois das dez preparações. Em lotes maiores, voltar à seleção e rolar para páginas não cacheadas pode deixar a fila sem imagens durante o processamento do restante.

**Correção/aceite:** dar prioridade ou uma cota justa às miniaturas visíveis, mantendo prefetch abaixo da preparação. A primeira miniatura visível deve ser atendida após no máximo a operação nativa já em curso e o quantum documentado, não após todo o lote.

### A13 — Cabeçalho raster válido não garante admissão utilizável

**Local:** [ingest.rs:318](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/ingest.rs#L318).

PNG/JPG/BMP/TIFF são admitidos por `image_dimensions` e limites geométricos. A decodificação completa só acontece depois. O caminho DOCX já valida a mídia antes da admissão, mas o lote raster não tem a mesma garantia.

`audit_04`, na segunda e terceira passagens, usou um PNG 512 × 512 com cabeçalho válido e metade do conteúdo: `import` retornou sucesso e `load_native` falhou. O primeiro fixture, de apenas 33 bytes, foi corretamente rejeitado e não foi contado como defeito.

**Impacto:** uma imagem sem pixels decodificáveis pode entrar no lote ou substituir um projeto antes de falhar na prévia. Recuperação depende de excluir, desfazer ou reabrir.

**Correção/aceite:** validar a carga necessária antes de confirmar a importação, ou usar admissão transacional com descarte explícito de inválidas. Truncar IDAT/scan data mantendo cabeçalho não deve substituir o projeto válido; lotes mistos precisam relatar os descartes.

### A14 — TIFF de múltiplas páginas sem aviso de redução

**Local:** [ingest.rs:318](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/ingest.rs#L318), [ingest.rs:400](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/ingest.rs#L400).

Um TIFF é representado por um único `Source::Image`, sem índice de quadro. `audit_11` importou um TIFF comprovadamente com dois frames e recebeu apenas uma tela, sem indicação de que havia outra página.

**Impacto:** scans TIFF podem perder páginas silenciosamente na seleção. Isto é uma limitação de escopo não sinalizada, diferente de um formato explicitamente não suportado.

**Correção/aceite:** importar cada frame com identidade estável, ou detectar múltiplos frames e avisar/rejeitar explicitamente enquanto o recurso não existir. Um TIFF de duas páginas não pode parecer ter sido integralmente importado como uma única tela.

### A15 — `--inspect` gera falso erro para remoção individual explícita

**Local:** [quality.rs:71](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/quality.rs#L71), [quality.rs:117](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/quality.rs#L117), [processing.rs:573](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/processing.rs#L573), [app_review_ui.rs:80](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_review_ui.rs#L80).

O diagnóstico constrói `values-preserved.png` apenas desligando `settings.remove_values`. A política efetiva mantém `ReviewChoice::Remove` individual ativo. As duas imagens podem, corretamente segundo essa política, continuar apagando o mesmo valor. O diagnóstico então exige diferença e retorna erro.

**Reprodução no executável de produção:** uma sessão com um valor manual Remove resultou em **exit 1**, `O controle de remoção não alterou nenhum pixel`, embora o QA estivesse aprovado. O original tinha **377 pixels escuros**, a imagem normalizada tinha **zero**, e a imagem chamada `values-preserved` era idêntica à normalizada. A sonda `audit_10` confirmou a regra subjacente.

**Impacto:** evidência de qualidade falsa, nome de baseline incorreto e diagnóstico que reprova uma limpeza bem-sucedida. A legenda global Remover valores confirmados também não comunica claramente que decisões individuais podem continuar ativas; a prioridade individual em si pode ser intencional.

**Correção/aceite:** definir a comparação pretendida e criar uma política efetiva que preserve todos os valores para esse baseline, sem gravar mudanças na sessão. Testar leituras automáticas e escolhas individuais. Esclarecer o alcance do controle global na UI.

### A16 — Conversão RVA do empacotador mistura tamanho e offset

**Local:** [tools/package.py:193](../tools/package.py#L193).

O parser começa a ler a seção em `off + 12`: obtém `VirtualAddress`, `SizeOfRawData` e `PointerToRawData`. Depois usa `max(vs, raw)` como extensão virtual. O terceiro número é um offset de arquivo, não `VirtualSize`, que está em `off + 8`.

O fixture estrutural de PE x64 separou `.rdata` e `.idata` e declarou a dependência `missing_hmi_runtime.dll`. O helper real retornou **lista vazia**: calculou offset `0x7000` para o RVA `0x3000`, em vez de `0x6400`, e leu um descritor vazio.

**Impacto:** a verificação de dependências pode não detectar uma DLL em certos layouts futuros. O pacote atual foi aceito pelo CI; não foi demonstrado que ele esteja sem DLL.

**Correção/aceite:** ler os campos corretos, validar limites, diretórios e descritores e testar seções com offsets físicos distintos de seus RVAs. O fixture deve produzir a dependência declarada e o gate deve rejeitar sua ausência.

### A17 — Prefixo de fórmula em CSV exportado

**Local:** [inventory.rs:145](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/inventory.rs#L145).

O writer faz escape sintático de CSV, mas não trata texto que planilhas podem interpretar como fórmula. `audit_21` exportou uma região com texto `=1+1` e confirmou esse conteúdo como uma célula CSV comum. O caminho XLSX usa `write_string`, uma diferença relevante.

**Impacto condicionado:** ao abrir o CSV em uma planilha que interpreta fórmulas, conteúdo vindo de OCR, documentos ou edição pode ser executado como fórmula. Não houve execução de fórmula ou demonstração de exfiltração nesta auditoria. O comportamento e os limites de mitigação são descritos pela [OWASP](https://community.owasp.org/attacks/CSV_Injection).

**Correção/aceite:** distinguir CSV de intercâmbio fiel e saída destinada a planilhas, com política documentada para campos textuais e reimportação. Não prefixar indiscriminadamente todos os números negativos. Testar os consumidores suportados; não apresentar apenas aspas CSV como proteção suficiente.

### A18 — Falha de modelo não acompanha seu reparo

**Local:** [hmi_seg.rs:142](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/hmi_seg.rs#L142), [hmi_seg.rs:323](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/hmi_seg.rs#L323), [app_review_ui.rs:157](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_review_ui.rs#L157).

Uma falha põe o `STATUS` global em 2. `model_available` continua falso mesmo que outro conteúdo/contrato válido tenha sido instalado. A chave de UI só aparece quando essa função retorna verdadeiro. Com preferência Off, não há uma inferência bem-sucedida para limpar o estado.

`audit_19` provocou uma falha real de parsing ONNX, substituiu o arquivo e contrato pelo fixture válido e comprovou: `Contract::read` passou, Off manteve a inferência desligada e `model_available` continuou falso.

**Impacto:** o operador pode ficar sem a chave para ativar o modelo reparado. Reiniciar ou restaurar mais ajustes do que o necessário vira uma recuperação implícita.

**Correção/aceite:** vincular sucesso/falha à identidade do modelo e invalidar a falha quando ela mudar. Disponibilidade, preferência e erro de execução devem ser estados distintos. Reparar o modelo com a preferência Off deve permitir ativá-lo sem reiniciar nem restaurar todos os ajustes.

### A19 — Custo quadrático no cálculo e navegação das regiões

**Local:** [review.rs:35](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/review.rs#L35), [review.rs:113](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/review.rs#L113), [app_elements.rs:41](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_elements.rs#L41), [app_elements.rs:106](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/app_elements.rs#L106).

Para cada leitura, as associações percorrem regiões e candidatos recíprocos. Para cada remoção, o conflito percorre novamente a página. A lista de estados e Próxima pendência repetem esses percursos. O cache usa `content_rev` global, alterado também por conclusões de outras telas em fundo.

`audit_20` mediu, em debug, associação de 250 regiões em aproximadamente **4,25 ms**, contra **71,19 ms** para 1.000; o cálculo de estados também cresceu. O indício de escala é corroborado pelos loops aninhados, não por um limite temporal de produção. Sessões admitem até 50.000 regiões por página.

**Impacto:** páginas densas podem perder fluidez e a revisão da tela em foco pode recalcular dados quando outra tela termina.

**Correção/aceite:** índices espaciais/por tipo, caches por revisão da página e reaproveitamento de estados na navegação. Medir 250/1.000/5.000 regiões no executável otimizado, incluindo edição, foco e conclusão de outra página. Não remover proteções para reduzir o custo.

## P3 — manutenção e clareza

### A20 — Documentação auxiliar diverge do contrato atual

**Local:** [templates/README.md:3](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/templates/README.md#L3), [runtime/models/README_ORT_RUST_v10.md:7](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/runtime/models/README_ORT_RUST_v10.md#L7), [inventory.rs:459](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/inventory.rs#L459).

O guia do template ainda diz pipeline 13, enquanto o template e a aplicação estão em 14. O README legado de modelos aponta para `docs/SEGMENTACAO_ONNX_V10.md`, que não existe. A documentação de inventário também não distingue claramente `text/kind/remove/coordenadas` de campos derivados como `value`, `unit` e `policy_action`: `audit_22` editou esses três últimos, e a importação aceitou o arquivo sem alterar a página.

**Impacto:** instruções de instalação de modelo e edição de inventário podem levar a ações sem efeito ou ao contrato errado. O README legado em runtime é principalmente um risco de manutenção/instalação manual, não evidência de quebra do pacote atual.

**Correção/aceite:** corrigir versão e link, retirar ou marcar o documento legado e listar campos editáveis/derivados na planilha e no guia. Não alterar textos legais de terceiros: um link quebrado encontrado num aviso de libjpeg-turbo foi excluído da contagem de defeitos do app.

### A21 — Wrapper de exportação sem comportamento próprio

**Local:** [ingest.rs:365](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/197ef82f3c31866935d47262e7e10fad556a6aac/src/ingest.rs#L365).

`load_for_export(source, _settings)` só chama `load_native(source)` e ignora os ajustes. É uma distinção residual de caminhos de carga que agora são compartilhados.

**Impacto:** redundância benigna e possibilidade de o leitor supor uma política específica de resolução/qualidade que não existe. Não foi demonstrado prejuízo de desempenho ou imagem nessa função.

**Correção/aceite:** remover o parâmetro sem efeito e consolidar a chamada, ou documentar uma responsabilidade real da fronteira. A mudança deve manter a equivalência entre prévia e exportação. É limpeza posterior aos defeitos funcionais, não pré-requisito para a conversão.

## Ordem sugerida e regressões de fechamento

1. **Integridade da revisão/saída:** A01, A02 e A03. Conferir snapshots aprovados, preservar a intenção pendente e aplicar uma política de QA única.
2. **Identidade e geometria:** A04 e A05. Introduzir identidade estável e translação sem expansão de máscaras; depois revisar seleção e reimportação.
3. **Decisões e recuperação:** A08, A09, A10, A11 e A18. Uma transição de decisão e uma política de validade por camada de cache.
4. **Interação e lote:** A06, A07, A12 e A19. Tirar hashes pesados da UI, evitar repetição por capacidade e dar atendimento justo às miniaturas visíveis.
5. **Entrada, integração e diagnóstico:** A13, A14, A15, A16 e A17. Importação transacional, aviso de frames, baseline correto, parser e CSV.
6. **Manutenção:** A20 e A21.

Os testes que hoje comprovam defeitos devem ser convertidos para afirmar o comportamento corrigido. Não adicionar suas asserções atuais à suíte de aceite como se o defeito fosse desejado.

## O que não foi contado como defeito

- WebP/GIF/EMF/WMF continuam fora do escopo documentado; não foram apresentados como novas regressões.
- Perfis antigos de resolução ainda participam da leitura de geometria de inventários. Sua presença no código não prova código morto.
- Placeholders, neutralização, acabamentos e outras opções legadas têm função de compatibilidade de sessões; removê-las indiscriminadamente poderia causar outra mudança silenciosa.
- O modelo sintético testa contrato/integração, não qualidade semântica. A ausência de pesos treinados não é um bug de importação.
- O controle negativo PNG de 33 bytes foi rejeitado corretamente.
- A aceitação do PE sintético não comprova que os artefatos atuais estejam incompletos; o CI atual está verde.
- A prioridade de Keep frente a uma heurística é deliberada. A09 trata de comandos manuais que mudam apenas parte do estado; A15 trata de um diagnóstico que interpreta a política incorretamente.

## Evidências e reprodução local

Os artefatos locais da auditoria estão em `.dev/audit3/` e não alteram a implementação do app:

- `setup.py`, `build.py`, `extend.py`, `extend3.py` e `probes.rs`: criação da cópia e sondas instrumentadas.
- `probes-round1.log`: investigação inicial e controle negativo.
- `probes-round2b.log`: 18 selecionados aprovados; todos os casos desta passagem foram repetidos na terceira.
- `probes-round3.log`: 23 selecionados aprovados.
- `tools_probe.py` e `results/python/tools-results.json`: fixture PE e verificação de links.
- `cli_probe.py`, `cli.stderr.log` e `results/cli/inspection/quality.json`: falso erro do `--inspect` no executável de produção.
- `fmt.log`, `clippy.log`, `python-tests.log` e `baseline/`: verificação do checkout original.

Comandos usados incluem `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `python -m unittest discover -s tools`, `cargo test --workspace --locked --no-run`, execução das cópias dos binários de testes e `HMI_Migration_Tool.exe --inspect <pasta-nova> <sessão.pivision>`.

Os contadores foram adicionados **somente na cópia isolada** para observar bytes e chamadas. Não foi instalado modelo de cliente nem adicionada dependência ao projeto. Pillow já disponível no ambiente foi usado apenas para gerar fixtures de imagem/TIFF.

O encerramento da suíte padrão e a lista estruturada de evidências estão no arquivo complementar [evidências](audits/197ef82-evidencias.json).

Os [logs sanitizados](audits/197ef82-sondas.log) preservam a evidência neutra da auditoria. O patch antigo foi arquivado localmente fora do pacote porque reproduz código retirado e afirma os defeitos históricos. As regressões atuais estão em src/audit_fixes.rs, src/app_regression.rs e nos módulos correspondentes; veja [correções A01–A21](CORRECOES_AUDITORIA_4.1.3.md).

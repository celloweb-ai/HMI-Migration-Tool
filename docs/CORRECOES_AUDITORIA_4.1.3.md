# Correções dos 21 achados — 4.1.3

Base: auditoria do commit `197ef82`, descrita no [relatório original](AUDITORIA_TRIPLA_4.1.2_197ef82.md). Pipeline à época: **15**; consulte o [estado atual](ESTADO_ATUAL.md) para a versão corrente. O relatório original descreve defeitos da versão auditada; suas sondas não são testes de aceitação das correções.

## Integridade da revisão — P1

| ID | Correção | Regressão |
|---|---|---|
| A01 | Exportação GUI transporta a assinatura aprovada e recusa origem, recorte, reconhecimento ou política alterados, antes do trabalho e antes de publicar. A operação headless que admite OCR é distinta. | `a01_reviewed_export_*` |
| A02 | QA final reprovado interrompe a publicação; a página não conta como exportada. Uma revisão GUI falha inteira. | `a02_final_qa_failure_*` |
| A03 | Intenção de retirada é independente de Pendente. Uma solicitação não resolvida continua bloqueante; Manter a cancela explicitamente. | `a03_requested_pending_*` |
| A04 | UID persistente identifica regiões e associações; inventário valida UID e revisão. Seleção e resultados locais não podem atingir um substituto com caixa igual. | `a04_stale_inventory_*`, regressões de seleção |
| A05 | A edição das coordenadas usa a inversão do deslocamento e das dimensões originais, sem aplicar duas caixas envolventes. | `a05_rotated_inventory_*`, ângulos 0°, ±1°, ±2,5°, ±5° |

## Funcionamento e desempenho — P2

| ID | Correção | Verificação |
|---|---|---|
| A06 | Integração opcional de segmentação retirada integralmente a pedido do produto. Não existe validação dos seus pesos na UI. | Ausência dos módulos, preferência, fixture, instalador e provisionamento específicos |
| A07 | Cache compartilhado de metadados/assinaturas, limitado a 4096 entradas; leitura pesada fora do mutex. Preserva o intervalo de proteção para escrita recente. | Contadores de bytes em 17/100/295 origens estáveis e reutilização entre threads |
| A08 | Um método compartilhado separa leitura/unidade com decisões explícitas e UIDs distintos. | `a08_shared_split_*` e salvar/reabrir |
| A09 | Área manual, promoção e OCR local usam a mesma operação de decisão, substituindo Keep anterior. | `a09_manual_area_*` e regressões da interface |
| A10 | Reaproveitamento do worker acompanha geração de privacidade e identidade do reconhecimento. Resultados concluídos do projeto permanecem explícitos. | `a10_clearing_ocr_*` |
| A11 | Chave de motor e reconhecimento usa conteúdo forte dos assets, além dos metadados baratos de UI. | Troca de conteúdo com tamanho/mtime preservados |
| A12 | Comandos explícitos têm prioridade; até quatro miniaturas visíveis antes de avançar uma preparação; prefetch por último. | `a12_visible_thumbnails_*` |
| A13 | Importação raster decodifica pixels e valida limites/versão antes de admitir o arquivo; rejeição preserva a sessão aberta. | `a13_raster_admission_*` e recuperação de importação |
| A14 | TIFF multipágina é recusado explicitamente, com orientação para separar quadros. Não há importação parcial silenciosa. | `a14_real_multipage_tiff_*`, TIFF real de dois IFDs e controle de quadro único |
| A15 | A referência de preservação do diagnóstico suspende escolhas individuais de retirada; a contagem usa a política efetiva. | `a15_inspection_baseline_*`, inspeção real de uma sessão sintética |
| A16 | Parser PE valida cabeçalhos, limites, terminadores e seções com VirtualAddress/RawSize/RawPointer nos offsets corretos. | `tools/test_pe_imports.py`, PE32/PE32+ e entradas truncadas |
| A17 | CSV de planilha escapa prefixos de fórmula com marcador reversível. JSON e XLSX mantêm strings fiéis; XLSX usa células de texto. | `a17_spreadsheet_safe_*`, prefixos perigosos e apóstrofos em três formatos |
| A18 | Resolvido pela retirada da integração de segmentação; não existe estado de falha obsoleto desse modelo. | Mesma remoção de A06; OCR e seu ONNX Runtime permanecem |
| A19 | Índice espacial, lookup por UID, melhor associação sem ordenações completas, política compartilhada por página e cache por revisão da página em foco. Sobreposição extrema retorna ambiguidade. | `a19_occurrence_index_*`, 1000 leituras comparadas ao percurso exaustivo; limite de 4096 candidatos |

## Manutenção — P3

| ID | Correção | Verificação |
|---|---|---|
| A20 | Documentação corrente e template alinham pipeline 15, schema 2, campos derivados e migração. Registros antigos estão identificados como históricos. | Desserialização dos templates e revisão de documentação |
| A21 | Wrapper `load_for_export` e parâmetro sem efeito retirados. O caminho final usa a carga nativa compartilhada. | Ausência do wrapper e testes de carga/exportação |

## Mudanças de produto desta rodada

O fluxo passa a três etapas, com exportação na revisão. O ZIP sempre inclui PNG sem perdas, JPG de qualidade 100 e Tags.xlsx consolidado. A abertura mostra todos os formatos aceitos. O progresso comunica a fase real do OCR. Pendências, decisões individuais e ações por categoria ficam distintas; tooltips têm texto legível e largura limitada.

As regressões gráficas incluem PSD acionado neutro, estados de bombas, molduras ciano pequenas, seletores de nível, indicadores vazios, proteção manual e recuperação de leituras pequenas. As correções são locais e condicionadas a contexto; não há passe global para apagar ruído ou cores de processo.

A recuperação de posição contempla as famílias de válvulas de controle compartilhadas pelo render e pelo OCR, incluindo PDV, MOV e HCV. A confirmação local preserva a janela completa dos glifos e exige concordância de texto; não usa a geometria isolada para autorizar apagamentos. A neutralização de preenchimentos de bombas mede o tom do contorno original para conservar também traços cinza.

Três regressões adicionais tratam as falhas encontradas nas referências completas: caixas duplicadas de unidade, número parcial e relógio não podem proteger uma leitura confirmada; tubulações espessas não são classificadas como câmaras de nível; o apagamento do ponteiro conserva a parede do vaso mesmo junto à extremidade curva. Decisões manuais e rótulos estáticos permanecem protegidos. A versão do reconhecimento foi incrementada para invalidar análises anteriores a essas correções.

MSI e Setup criam o atalho de área de trabalho por padrão. Os atalhos pertencem ao mesmo componente MSI do executável; o teste de instalação verifica destino, reparo e desinstalação, incluindo caminhos com espaços e área de trabalho redirecionada.

## Validação e limites

Resultados finais e CI do commit entregue são registrados em [Estado atual](ESTADO_ATUAL.md). Durante o desenvolvimento, falhas intermediárias foram usadas para corrigir os casos, incluindo expectativas do antigo contrato PNG/JPG exclusivo. Elas não equivalem à aceitação final.

Os fixtures públicos são sintéticos. Documentos e capturas privados usados como referência ficam fora do Git. GPU/DirectML e tarefas completas com operadores exigem validação própria. O QA limita a amostragem e não certifica todos os pixels ou textos de um documento não examinado.

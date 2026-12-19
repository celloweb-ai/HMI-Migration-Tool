# Auditoria de ruídos de remoção — 4.1.4

## Escopo e método

Rodada solicitada com dois auditores e um terceiro agente conferindo os achados e as correções. O primeiro examinou reconhecimento, geometria de leituras, unidades, decisões manuais e QA. O segundo examinou válvulas, bombas, indicadores de nível e máscaras de alarmes. O terceiro reproduziu os casos, confrontou controles positivos e negativos e revisou os patches dos dois e do integrador.

O ponto de partida desta rodada é `e260ac8`, na branch `fix/valve-status-square`. A versão pública 4.1.3 permanece separada. Foram examinadas cinco páginas de referência privadas e casos sintéticos neutros. As imagens e o documento de origem privados não integram o repositório. Os testes incorporados usam geometria e pixels sintéticos.

Não se tratou toda marca residual como falha da mesma borracha: a investigação separou omissão de OCR, caixa incompleta, componente de baixa opacidade, erro de classificação de símbolo e dano a região protegida. Uma leitura que nunca foi reconhecida não se resolve ampliando indiscriminadamente a máscara.

## Achados confirmados e correções

A rodada reúne **14 achados confirmados e corrigidos**. RN-06 e SC-08 foram descobertos depois da aceitação histórica v9; a validação final v10 está registrada abaixo.

| ID | Prioridade | Evidência e causa | Correção e proteção contra regressão |
| --- | --- | --- | --- |
| RN-04 | P1 | Uma região manual **Manter/Proteger** que sobrepunha a parte superior da leitura perdia tinta. O recorte heurístico das caixas de proteção descartava a sobreposição; a referência de proteção no render final era posterior ao dano. | Preservar integralmente proteções explícitas e unidades; guardar pixels originais antes da limpeza e restaurar a união das regiões explícitas. Somar o resultado ao QA final. Testar Protect, Value Keep, Unit Keep, unidade automática, troca de aparência e dano intencional na referência. |
| RN-02 | P2 | Uma leitura com componentes desconectados em cinza 20 e 175 removia apenas o mais escuro. O limiar relativo ao pico excluía a parte fraca. As duas leituras uniformes eram removidas, comprovando a dependência da combinação. | Recuperar componentes fracos inteiros e limitados ao núcleo confirmado, sem atravessar proteção, unidade ou linha. Manter o limiar forte que rejeita a área externa. Testar as duas ordens, campos claros, canvas escuro, vizinhas e decisões Manter/Proteger. |
| RN-03 | P2 | Em fonte real, colunas de 17 pixels sobreviviam em valores e 103/265 pixels de tom 182 sobreviviam em MOS sobre fundo 192. O QA limitado a tinta escura e 12% da área não os detectava. A parte numérica repete a causa de RN-02; MOS é um caso adicional de contraste baixo. | Completar franjas apenas após evidência de apagamento do componente; tratar o núcleo confirmado de MOS sem alargar a borracha às linhas vizinhas. QA compara componentes da fonte e detecta hastes coerentes pequenas, com limite de memória e polaridade local. |
| RN-01 | P2 | Um zero completo permaneceu porque o OCR classificou o conjunto como Label `) m3/hr`. A tinta e a unidade estavam intactas, e não havia Value removível. | Reanálise local limitada a campo, unidade conhecida e instrumento próximos; exigir concordância independente e separar número/unidade pela tinta. Uma pontuação ambígua não é convertida globalmente em zero. Falha da prova conserva a classificação original. |
| RN-05 | P2 | Uma ocorrência `M*` foi lida como `M大`; outra tinha caixa de M de apenas 9 px, deixando o asterisco. A ampliação poderia ainda perder uma decisão manual por deslocar o centro da nova caixa. | Confirmar localmente célula e asterisco real; preferir a prova completa independentemente da ordem. Migrar UID e decisão somente com correspondência única e comprovada. Conflitos e pares sem separação segura permanecem conservados/pendentes. |
| RN-06 | P2 | Um badge `MSUO` permaneceu como Label `MSU`, sem decisão manual. Sua borda superior ainda continha 369 pixels ciano nativos, correspondentes a 62 pixels no PNG anterior. Acertar apenas o texto não autorizaria limpar a borda fora da antiga caixa OCR. | Recuperar somente a ocorrência com moldura fechada e contexto de instrumento/campo comprovados; localizar o corpo com os componentes existentes e exigir leituras Page e Line concordantes. Contraste, margem e escala são usados apenas no recorte de reconhecimento. A geometria final inclui a moldura e sua linha ciano. Migrar Label `MSU` manual para Status `MSUO` somente com alvo confirmado, único e limitado, conservando UID e decisão; preservar valor, unidade e horário vizinhos. |
| SC-01 | P2 | A máscara de aviso preservava uma tubulação horizontal, mas cortava 26 pixels da equivalente vertical. | Aplicar continuidade estrutural nos dois eixos, mantendo proteção manual e controle sem aviso. |
| SC-02 | P2 | Indicadores com trilhos de 3/4 px perdiam colunas estáticas, afinando para 1 px. A seleção das paredes externas fazia as colunas internas parecerem preenchimento. | Agrupar a espessura dos trilhos e limpar entre suas faces internas; medir as tampas separadamente. Testar escalas, polaridades, espessuras e tampas assimétricas. Não inferir uma tampa oculta copiando a espessura da oposta. |
| SC-03 | P2 | Discos cinza com contorno sob uma tag de válvula eram classificados como triângulos pela densidade da caixa e perdiam todo o preenchimento. | Exigir base vertical e perfil de afunilamento de cada triângulo. Preservar discos, ocorrências sem contexto e regiões protegidas. |
| SC-04 | P2 | A carcaça da bomba era uniformizada, mas 1.243 pixels cinza da base permaneciam escuros. O detector de contorno confundia o próprio preenchimento com o limite da base. | Separar o tom do contorno do tom do preenchimento e incluir a base comprovada inteira, preservando seu contorno. |
| SC-05 | P3 | Um aviso deixava 39 pixels pretos dentro da caixa automática larga de uma tag. O resíduo ligado ao triângulo era preservado como se fosse pontuação do identificador. | Permitir apenas a porção conectada à semente colorida comprovada, dentro do halo limitado e sem ponte ao texto. Preservar o zero real da tag, unidades, decisões manuais e componentes que atinjam a borda do halo. |
| SC-06 | P2 | A validação nativa revelou 108 pixels de uma linha tracejada removidos ao apagar um horário. A ponta preservada era sinalizada pelo QA como tinta residual; duas outras leituras também incluíam pontas de sinais estáticos nas caixas OCR. O detector vertical reconhecia apenas continuidade sem intervalos. | Compartilhar uma prova limitada de colinearidade, tom, espessura e repetição dos traços entre limpeza e QA. Preservar os segmentos na fonte, registrá-los como arestas e verificar que o horário continua apagado. Controlar contra hastes de letras, caixas cortadas e escolhas Manter/Proteger. |
| SC-07 | P2 | Ao migrar uma decisão Manter/Pendente, a moldura ciano inteira da leitura era conservada e bloqueava o QA. O algoritmo testava sobreposição com a caixa externa da moldura, confundindo a região vazia interna com contato na tinta colorida. | Testar interseção com os pixels reais do componente. Manter valor ou unidade no interior não conserva a moldura; contato real de Keep/Protect com sua tinta mantém o contrato conservador de preservação. A anotação compacta de Tag mantida manualmente conserva o contrato anterior. Validar também as quatro migrações antigas de decisões. |
| SC-08 | P3 | Um pixel branco de antialiasing do título era contado como resíduo azul da toolbar. A soma saturada em canais de 8 bits fazia o branco 255 satisfazer uma comparação de contraste que deveria exigir diferença real entre canais. | Calcular o contraste com aritmética mais larga, preservando os pixels do título. Testar todos os 256 tons neutros, cores próximas do branco, azul real, proteção e contagens 0/3/7. O limiar de reprovação do QA permanece inalterado. |

## Riscos encontrados durante a revisão dos patches

Na primeira aceitação v10, a nova caixa de MSUO incluía a moldura inteira, mas ainda era tratada como uma caixa de texto. Seus subpasses com padding atingiam 108 pixels da linha tracejada lateral; o anel de amostragem misturava superfícies e estimava fundo 210 em vez de 192. A investigação isolou ainda uma interação de layout: a caixa ampliada modificava a exclusão textual da leitura vizinha, que apagava 299 pixels da moldura ciano antes da detecção de bordas. O QA bloqueou essas versões; não houve publicação. A correção captura a moldura fechada de MSUO e seu fundo na fonte, limpa somente seu interior comprovado e conserva componentes coloridos que cruzam sua fronteira. A linha ciano interna isolada continua removível. As provas de estrutura protegem os dois subpasses genéricos, incluindo o padding. As bordas coloridas também são identificadas antes da limpeza textual: guardam-se somente os pixels que o classificador existente autoriza retirar, aplicados depois com nova checagem de proteção. Nenhum critério foi relaxado para aceitar uma moldura aberta; o QA mantém a referência RGB original.

- O limiar menor de MOS não pode ser usado de forma descontínua para medir uma linha: a continuação fraca fora da caixa também precisa ser visível ao detector de estrutura.
- Um campo claro em canvas escuro exige polaridade da própria ocorrência, tanto na captura de franjas como na referência de QA.
- A primeira prova de OCR não é necessariamente a mais completa. Uma prova estreita antiga não pode vencer uma confirmação posterior de `M*` por estar antes no vetor.
- Uma ampliação de caixa não autoriza substituir silenciosamente Manter ou Pendente; geometrias conflitantes exigem decisão conservadora e resultado independente da ordem.
- A concordância de texto em uma palavra recortada não comprova a moldura inteira. A recuperação de `MSUO` exige também a geometria fechada da fonte; sem prova concordante, o Label original permanece conservado.
- O limite genérico de tamanho de flags não substitui a prova local de uma ocorrência. A integração de `MSUO` aceita apenas as duas caixas completas concordantes com a moldura real, mantendo o limite genérico existente.
- Um contador de cor pode falhar no extremo branco mesmo sem alterar a imagem. Corrigir a aritmética do detector evita um falso positivo sem retocar o antialiasing legítimo.
- Uma tampa preta encostada em preenchimento preto pode ser indistinguível da parte dinâmica. O caso ambíguo é conservado; o teste não inventa uma separação ausente nos pixels.

## Validação

### Histórico aceito com reconhecimento v9

Antes da descoberta de RN-06 e SC-08, as regressões dirigidas de sinais, integração com leitura/horário e molduras passaram. A suíte daquela etapa passou com **302 testes Rust**, **1 teste CLI** e **17 testes Python**, sem falhas. Os 13 testes ignorados na execução padrão não são contados nesses 302; a aceitação de preparação com OCR real foi executada separadamente e passou, incluindo reaproveitamento e igualdade entre prévia e PNG exportado.

Formatação, Clippy com `-D warnings`, neutralidade, compilação otimizada e autoteste do portátil passaram naquela etapa. As cinco páginas de referência passaram no QA v9: zero regiões numéricas/dinâmicas residuais detectadas, zero danos nas arestas e proteções verificadas e auditoria sem atingir o limite de amostragem. A conferência independente passou em **39 verificações de pixels**, incluindo a tinta de **90 unidades e 16 selos** e a preservação de 268 pixels da linha do horário, dos quais 108 eram apagados antes da correção. Essas verificações anteriores não incluíam o badge omitido de RN-06 nem o extremo branco de SC-08.

As regiões específicas de resíduo numérico, MOS, aviso e pé da bomba conferidas nessa etapa ficaram exatamente no fundo esperado, com diferença RGB máxima zero. A descoberta posterior dos dois casos adicionais mostra o limite desse resultado: os classificadores e as verificações explícitas não constituem certificação universal de ausência de ruído.

As quatro migrações v9 de sessões anteriores, cruzando leitura recuperada e modo `M*` com decisões **Manter/Pendente**, passaram com exit 0 e QA aprovado. UID, escolha e pixels mantidos foram preservados, sem sombras concorrentes de OCR; a moldura ciano foi removida sem atingir o valor ou a unidade. Os 20 cenários de interface daquela etapa também passaram, sem erros e sem gravação de preferências.

### Validação final com reconhecimento v10

O reconhecimento foi atualizado para v10 para invalidar o cache que conservava `MSU` como Label; na conclusão inicial o pipeline permanecia em 15. O [complemento de interface e proteção](REVISAO_FINAL_4.1.4.md) passa a 16. Passaram as regressões dirigidas de recuperação, migração, molduras, estruturas e toolbar/título. Os controles cobrem ausência de prova, contradição entre motores, contexto obrigatório, moldura incompleta ou ambígua, vizinhas e decisões Manter/Pendente/Remover. O teste de bordas demonstra que o detector tardio continua recusando a moldura aberta, enquanto a referência comprovada na fonte permite concluir sua remoção.

O teste local ignorado de recuperação foi executado separadamente e passou: Line leu `MSUO` com confiança 0,9918 e Page com 0,9727, ambos associados à moldura completa da fonte. O helper de render revalidou sua geometria e o fundo 192 sem executar OCR.

A suíte final passou com **322 testes Rust**, **1 teste CLI** e **17 testes Python**, sem falhas. Os 14 testes ignorados na execução padrão não são contados nesses 322; preparação com OCR real e recuperação local foram executadas explicitamente. A preparação confirmou reaproveitamento e igualdade entre prévia e PNG exportado. Formatação, Clippy com `-D warnings`, neutralidade, compilação otimizada e autoteste do portátil passaram.

As cinco referências passaram no QA final, sem resíduos numéricos/dinâmicos detectados, cores de alerta residuais, dano nas proteções ou arestas verificadas, nem limite de amostragem atingido. A conferência independente aprovou **48/48 verificações de pixels**, incluindo 90 unidades e 16 selos nos critérios de preservação. O corpo e a moldura de MSUO ficaram integralmente no fundo esperado em 7.020 pixels, com seus 369 pixels ciano removidos. Os 268 pixels do sinal junto ao horário permaneceram exatos, incluindo os 108 antes danificados. Os 2.691 pixels da moldura vizinha, incluindo os 299 antes cortados, permaneceram íntegros até sua limpeza; depois não restou ciano nesse componente.

As **seis migrações Manter/Pendente** passaram com QA aprovado e exit 0: leitura recuperada, modo `M*` e a antiga Label `MSU` recuperada como `MSUO`. UID, decisão e pixels mantidos foram preservados, sem sombras concorrentes. Os 20 cenários de interface passaram sem erros nem gravação de preferências. O Help completo passou nos testes de parser, busca e atalhos e em 52 combinações de assunto, idioma e dimensão da janela; sua renderização foi conferida no portátil.

O CI Windows complementa os ensaios locais com Rust 1.99.1, auditorias, empacotamento e instalação/desinstalação de MSI e Setup em runner descartável. A integração e a publicação usam a execução aprovada do commit atual; aprovações de revisões anteriores não substituem esse vínculo. As notas da distribuição registram a proveniência dos binários.

### Comandos e rotas exercitadas

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-run --message-format=json
python -m unittest discover -s tools
python tools/accept_preparation.py
python tools/package.py
python tools/check_neutrality.py --repo
```

No Windows local, os executáveis de teste gerados pelo Cargo foram copiados para uma pasta isolada antes da execução, com quatro threads e cache de teste separado. O CI usa `cargo test --workspace --locked`. As inspeções documentais usam `--page … --inspect …`; o verificador compara os pixels nativos e as fontes e exige a identidade de reconhecimento correspondente ao executável testado. A etapa histórica exigiu v9; a aceitação atual exige v10. O teste `ocr::overrides::tests::local_canvas_override_recovery` usa uma referência fornecida explicitamente por variável de ambiente. Os scripts privados de inspeção e seus dados não integram o produto ou o repositório.

## Arquivos e responsabilidades

| Área | Arquivos |
| --- | --- |
| Polaridade local e preservação | `src/cv.rs`, `src/processing.rs`, `src/processing/protection.rs`, `src/processing/validation.rs` |
| Leitura fraca, MOS e sinais | `src/processing/fringes.rs`, `src/processing/faceplate.rs`, `src/processing/signals.rs`, `src/processing/noise_regression.rs` |
| Símbolos, molduras e QA do título | `src/experion_theme.rs`, `src/experion_theme/gauges.rs`, `src/experion_theme/borders.rs`, `src/experion_theme/title_toolbar.rs`, `src/processing/pumps.rs`, `src/processing/valve_alarms.rs`, `src/processing/valve_fills.rs` |
| OCR e decisões compatíveis | `src/ocr.rs`, `src/ocr/readouts.rs`, `src/ocr/modes.rs`, `src/ocr/overrides.rs`, `src/ocr/fusion.rs`, `src/ocr/paddle.rs`, `src/model.rs` |
| Moldura completa e linhas laterais | `src/processing/framed_status.rs`, `src/processing/faceplate.rs`, `src/processing/signals.rs`, `src/processing/validation.rs`, `src/processing/noise_regression.rs` |
| Guia completo incorporado ao app | `src/help_ui.rs`, `src/app.rs`, `docs/GUIA_DE_USO.md`, `docs/USER_GUIDE.md` |
| Estado e entrega | `README.md`, `CHANGELOG.md`, `docs/ESTADO_ATUAL.md`, `docs/CORRECOES_GRAFICAS_4.1.4.md`, este relatório |

## Limites

Os ensaios cobrem as fontes de referência e controles sintéticos, não todas as bibliotecas gráficas de HMI. A limpeza continua condicionada às regras de confirmação e proteção. Não foram promovidas a achado hipóteses sem reprodução, como alterações genéricas de polaridade de símbolos e uma possível interação de ESD com a limpeza de barras. O objetivo é eliminar ruído comprovado preservando símbolos e texto estático, sem desfoque ou retoque global para esconder diferenças.

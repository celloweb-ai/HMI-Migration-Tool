# Tela 3 — implementação da revisão UX Rev02

> Registro da implementação Rev02. As decisões posteriores retiraram as ferramentas de seleção/desenho/criação de regiões, fixaram o escopo em Esta tela e determinaram a preservação obrigatória de MOS e L/LL/H/HH. Os controles e testes históricos desta página devem ser lidos nesse contexto; o [guia de uso](GUIA_DE_USO.md) descreve o fluxo vigente.


Branch de desenvolvimento: `feat/review-ux-rev02`, baseada na publicação 4.1.4.
Referência funcional: HMS-UX-AUD-003 Rev02. Esta alteração não é uma nova
publicação da versão 4.1.4. A implementação e a validação local estão
registradas no [PR #5](https://github.com/celloweb-ai/HMI-Migration-Tool/pull/5),
mantido em rascunho para o aceite operacional.

O trabalho organiza a revisão em cabeçalho, fila e editor. A preparação das
selecionadas permanece automática. O operador confere uma tela pronta enquanto
as demais são processadas e solicita a validação vigente antes de Exportar.

| Achado | Implementação | Regressões dirigidas |
|---|---|---|
| F01 | Preparação, OCR, qualidade e validação separados; aprovação antiga não avança durante um rascunho. | T01–T03, T17–T19, T25 |
| F02 | Modo exclusivo para selecionar, criar, proteger ou inspecionar por retângulo. A troca de tela desarma o desenho. | T06, T07, T24 |
| F03 | Rascunhos fora de Page/Session e do inventário. Aplicar, descartar ou continuar editando antes de sair. Identidade de OCR local separada. | T10, T11, T25, T26 |
| F04 | Geometria compartilhada para separar número e unidade. Prévia na original, UID preservado, unidade reaproveitada e um desfazer. Classificação separada da divisão. | T12, T13, T27, T28 |
| F05 | Causas de qualidade vinculadas por UID; falhas globais abrem a comparação sem região arbitrária. | T09, T29 |
| F06 | Aparência em rascunho com prévia local e aplicação ao lote explícita. Regras têm limites estritos e conferência de candidatos pelo motor. | T15, T16, T21, T30, T31 |
| F07 | Seleção na fila ou imagem abre o editor diretamente. | T04, T05, T24 |
| F08 | Cabeçalho fixo e uma área de conteúdo para fila, editor ou consulta temporária. | T01, T04, T23 |
| F09 | Escopo explícito, causas conhecidas e contagens distintas de identificadores normalizados e linhas de saída. | T14, T18, T25, T32 |
| F10 | Localização por clique com caixas OCR ocultas; sobreposições oferecem candidatos. | T05, T08 |
| F11 | Removida a rolagem externa da lateral de revisão; ferramentas ancoradas fora da imagem. | T01, T22, T23 |
| F12 | RAM, filtros e contagens de pixels no diagnóstico. Bloqueios continuam acessíveis na fila e no rodapé. | T09, T29 |
| F13 | Guia e mensagens PT/EN sincronizados com os comandos da revisão. Inventário em Arquivo; Tags.xlsx permanece obrigatório no ZIP. | T04, T14, T22, T24 |
| F14 | Texto neutro, nomes de tipos, foco visível e testes de geometrias e contrastes. | T22–T24 |

### Arquivos e responsabilidades

| Área | Arquivos |
|---|---|
| Navegação, sessão e preparação | `src/app.rs`, `src/app_workflow.rs`, `src/app_session.rs`, `src/app_preparation.rs` |
| Fila, editor, rascunhos e ferramentas | `src/app_review_ui.rs`, `src/app_review_workspace.rs`, `src/app_review_editor.rs`, `src/app_review_problems.rs`, `src/app_elements.rs`, `src/app_canvas.rs`, `src/viewer.rs` |
| Prova geométrica, causas e saída | `src/processing.rs`, `src/processing/validation.rs`, `src/experion_theme.rs`, `src/worker.rs`, `src/export.rs`, `src/review.rs` |
| Compatibilidade e interface | `src/model.rs`, `templates/session.example.pivision`, `src/ui_kit.rs`, `assets/i18n-en-US.json` |
| Regressões e capturas | `src/app_review_workspace_tests.rs`, `src/app_regression.rs`, `src/app_smoke.rs` |
| Documentação e exclusão de temporários | `README.md`, `docs/GUIA_DE_USO.md`, `docs/USER_GUIDE.md`, `docs/ESTADO_ATUAL.md`, `templates/README.md`, este registro e `.gitignore` |

## Política da imagem

O fundo representa o sistema em repouso: equipamentos desligados, tanques
vazios, alarmes inativos, inibições desativadas e comandos não acionados.
Leituras confirmadas e estados M/M*/MSUO/ASUO seguem a limpeza automática.
MOS permanece com letras escuras em retângulo cinza-claro; alarmes exatos
L/LL/H/HH, unidades, identificadores, títulos, escalas e contornos permanecem.
Preenchimentos dinâmicos cinza-escuros reconhecidos ficam cinza-claros.
Tinta estrutural, legendas e números de etapas não são apagados apenas por
serem escuros ou conterem números.

A mudança de associação isolada não confirma uma remoção. Um campo composto
inconclusivo continua preservado e pendente. Uma tag legítima `TAG-000` pode ser
confirmada; uma criação cancelada com esse mesmo texto não entra nos dados.

O separador compartilhado conta a tinta dos caracteres, sem tratar espaços de
`Deg C` como letras. Um espaço entre número e unidade não pode ser confundido
com o início de um indicador de modo ao final do campo. A versão interna do
processamento passa de 17 para 18: análises anteriores são revalidadas, mantendo
recortes, regiões manuais e dados compatíveis. Isso não altera a versão de
distribuição do aplicativo.

## Rastreabilidade e compatibilidade

Um problema conserva tela, revisão, origem, recorte, causa e UID quando há
localização comprovada. Resíduos numéricos e de status recebem proveniência
da auditoria. Limites de amostragem e danos sem geometria continuam globais.
A fila regional usa a interseção com o recorte, o mesmo critério da validação
de exportação; ela não presume que somente centros internos sejam elegíveis.

A contagem de identificadores reconhecidos segue a normalização de tags.
A contagem de linhas de saída usa o mesmo filtro geométrico da planilha,
incluindo identificadores literais e excluindo ocorrências fora da saída.

Sessões e inventários continuam contendo somente dados confirmados. A revisão
não reintroduz o modelo opcional de segmentação retirado anteriormente. Os
modelos ONNX do OCR continuam com a mesma função de reconhecimento de texto.
Os documentos industriais fornecidos são referências privadas e não integram
fontes, testes públicos, instaladores ou pacotes de distribuição.

## Registro de validação

Execução local em 19 de dezembro de 2026: Windows x64, build 10.0.26300,
Rust/Cargo 1.99.1, alvo `x86_64-pc-windows-gnu` e OCR forçado para CPU.
O build usou um processo, os testes dois threads e
`RUSTFLAGS=-C link-self-contained=yes`, com cache de teste separado.

| Verificação | Resultado observado |
|---|---|
| `cargo fmt --all -- --check` | Aprovado. |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Aprovado sem warnings de compilação. |
| `cargo test --workspace --locked` | 408 testes unitários aprovados, zero falhas e 14 ignorados; 1 teste de CLI aprovado. |
| `python -m unittest discover -s tools` | 17 testes aprovados. |
| `python tools/accept_preparation.py` | Contrato com OCR real aprovado separadamente, em 55,20 s. |
| `hybrid_pdf_recovers_wide_and_small_tags_at_native_tile_seams --ignored` | Aprovado em 23,31 s: três PDFs sintéticos com texto nativo e tags raster grandes/pequenas nas bordas dos tiles. |
| `python tools/fetch_assets.py --offline` | Modelos de OCR, ORT, fontes e licenças locais verificados. |
| `python tools/check_neutrality.py --repo` | Aprovado, incluindo os arquivos novos preparados para commit. |
| `cargo-audit 0.23.0` com RustSec atualizado | Aprovado; 526 dependências verificadas e seis avisos permitidos de manutenção. |
| `cargo-deny 0.22.2 --locked check` | Advisories, bans, licenses e sources aprovados; uma permissão de licença não utilizada gera aviso. |
| `hmi-migration-tool.exe --ui-smoke .dev/ux-rev02/native-ui-final` | 23 capturas, zero erros registrados e nenhuma gravação de preferências pelo ensaio. |

O contrato de OCR contou uma execução inicial e reaproveitou seu resultado ao
renderizar e exportar. O PNG extraído do ZIP foi comparado pixel a pixel com a
prévia em resolução nativa. Uma mudança de recorte exigiu a segunda execução.
O teste do pacote também verifica PNG, JPG de qualidade 100 e `Tags.xlsx`, com
identificadores literais e coordenadas finais.

Dos 14 testes ignorados pela suíte geral, os dois contratos de OCR foram
executados explicitamente. Os outros 12 exigem fixtures privadas específicas.
As referências industriais lidas nesta rodada não substituem essas expectativas de pixels.
Não houve treinamento de modelo ONNX nem certificação do caminho de OCR por GPU.

Os avisos de manutenção do audit correspondem a `chrono`, `paste`,
`ttf-parser`, `zbus_names`, `zvariant` e `zvariant_derive`, sem upgrade corretivo
indicado pela ferramenta. O aviso do deny corresponde à permissão
`CDLA-Permissive-2.0` não encontrada nas dependências atuais. Não foram alterados
dependências, lockfile, política de licenças ou workflow para suprimir avisos.

Foram inspecionadas as capturas de revisão em inglês, revisão na janela mínima,
ajustes no tema escuro e editor no tema claro. Os arquivos e o manifesto local
ficam em `.dev/ux-rev02/native-ui-final/`; o ensaio usa a demonstração neutra do
aplicativo. O CI remoto permanece rastreável no PR. Sua execução inclui também
empacotamento e testes de instaladores em runner isolado, sem instalar nada no
Windows do operador durante esta validação local.

### Cobertura dos cenários

Os nomes T01–T32 identificam os critérios do parecer. Um teste pode cobrir
partes de mais de um critério; eles não representam 32 certificações de uso.
As regressões novas ficam em `src/app_review_workspace_tests.rs` e
`src/processing/validation.rs`, complementadas pelos contratos existentes.

| Critério | Evidência automatizada ou limite |
|---|---|
| T01 | Cabeçalho de tela pronta, qualidade local, lote parcial e validação vigente; contrato existente de avanço entre etapas. |
| T02 | Estado de OCR distingue reconhecimento, reutilização e cancelamento; o progresso não depende de `Page.analyzed` isoladamente. |
| T03 | Qualidade com falha ou antiga permanece distinta de aprovação; validação incompatível não avança. |
| T04 | Clique real na fila abre editor sem expandir seções; editor e fila são medidos nos layouts lógicos. |
| T05 | Clique na original com uma região abre o editor; sobreposição abre candidatos e conserva os demais dados. |
| T06 | Ferramentas exclusivas; inspeção por retângulo permanece sem operação coletiva de remoção. |
| T07 | Cancelamento do gesto não cria região parcial nem cancela OCR; trocar de tela desarma a ferramenta. |
| T08 | Hit test continua com caixas ocultas; a escolha não altera a preferência de exibição. |
| T09 | Causas locais conservam UID; causa global não recebe a primeira região como destino. |
| T10 | Criações canceladas não entram em Session nem inventário; os dados confirmados permanecem iguais. |
| T11 | Tag real `TAG-000` aplicada persiste; contratos de exportação verificam identificadores literais e coordenadas da planilha. |
| T12 | Separação de `12,5 bar`, `75%` e `120 L/h`, unidade única, identidade e vínculos preservados; um desfazer recompõe os dados. |
| T13 | Falha de prova geométrica ou ausência de pixels não confirma nem remove; correção de classificação é uma transação distinta. |
| T14 | Associação isolada não confirma tinta numérica; importação e saída mantêm os vínculos por ocorrência. |
| T15 | Aparência em rascunho altera só a prévia em foco; confirmação do lote altera configuração e exige nova validação. |
| T16 | Restaurar aparência conserva regras, recorte, OCR e regiões; a confirmação tem um desfazer. |
| T17 | Cancelar, retomar e repetir falha preserva as telas prontas e agenda somente dependências pendentes. |
| T18 | Escopo local não salta para outra tela; busca explícita no lote e retorno recuperam vistas e contexto compatíveis. |
| T19 | Retorno atrasado não aprova rascunho; descartar edição pode reutilizar a prova dos dados que não mudaram. |
| T20 | Contratos de render/exportação com PNG nativo, JPG 100, 3072 × 1806 e Tags.xlsx. Aprovação das diferenças por profissional permanece humana. |
| T21 | Migração da versão interna, sessões anteriores e importação de esquema 2 com rejeição integral de duplicatas ou dados inválidos. |
| T22 | Contraste calculado sobre fundos reais da paleta; temas e idiomas nos estados de fila, editor e aparência. Capturas nativas complementam a simulação. |
| T23 | 18 combinações lógicas, dois temas, dois idiomas e três estados, verificando limites dos comandos. Não substitui a matriz física de monitores/DPI. |
| T24 | Tab não grava edição; fechar restaura foco da fila; Enter reabre a ocorrência; atalhos da fila não atuam de outro controle. Atalhos globais conservam as guardas de digitação e rascunho. |
| T25 | Lote parcial, edição e validação antiga; OCR local atrasado, nova ocorrência e descarte durante OCR não sobrescrevem nem deixam a interface ocupada. |
| T26 | Confirmação e identidade distinguem criação cancelada de uma tag legítima, sem lista proibida de textos de exemplo. |
| T27 | Geometria manual/automática compartilhada, espaços na unidade e indicador M ao final; limites de número e unidade são conferidos. |
| T28 | Separação é restrita a Valor; Label, Protect e classificação ainda não aplicada não recebem confirmação implícita. |
| T29 | Esgotamento real do orçamento de amostragem gera bloqueio global; avisos informativos não recebem UID inventado. |
| T30 | Vinte mudanças de cor não alteram Page, revisão de conteúdo ou fila de preparação; aplicar gera uma alteração reversível. |
| T31 | Exatos/prefixos, rejeição integral dos limites 64/4096 e `*` isolado; candidatos usam o mesmo motor com posição, tipo e proteção. |
| T32 | Interseção com recorte e contagem de linhas seguem a geometria efetiva usada pelo exportador. |

### Medição da separação

O ensaio T27 usa blocos de tinta em uma imagem sintética de 260 × 40 px,
associados ao reconhecimento `28.5 Deg C M`. Com a contagem bruta de
caracteres, a caixa de unidade abrange as colunas 100–195, incluindo M. Com o
contrato compartilhado, ela abrange 100–145 e exclui o indicador em 190–195.
A caixa numérica conserva 30–71 nos dois casos. O passe de descarte de
indicadores só atua depois de conservar os caracteres do número e da unidade.
Esse teste mede geometria; não constitui treinamento nem avaliação de acurácia
do OCR em telas industriais.

O ensaio automatizado de T23 combina duas dimensões lógicas, três larguras de
lateral e três escalas do egui, nos temas e idiomas suportados. Essa simulação
não certifica todos os monitores e ajustes de DPI do Windows. O aceite com
cinco a oito operadores e a comparação visual aprovada por profissional de
automação permanecem requisitos de validação humana; não foram realizados
automaticamente.

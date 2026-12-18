> Registro histórico da 4.1.2. O fluxo atual de três etapas, a saída conjunta e a retirada da segmentação estão no [estado 4.1.3](ESTADO_ATUAL.md). Critérios substituídos não descrevem a versão atual.

# Qualidade da conversão — HMI Migration Tool 4.1.2

> Registro da rodada anterior. O fluxo e as decisões de produto vigentes estão em [Fluxo e fidelidade 4.1.2](FLUXO_E_FIDELIDADE_4.1.2.md) e [Guia de uso](GUIA_DE_USO.md).

Esta rodada trata sete grupos de falhas encontrados na revisão visual de documentos locais. As imagens, os PDFs e as sessões de cliente ficam fora do repositório. As regressões versionadas usam desenhos e identificadores sintéticos. O pipeline interno passa de 10 para 11 para invalidar análises antigas.

## Correções

| Achado | Causa e correção | Proteção / verificação |
|---|---|---|
| Q01 — Valores não removidos | Mantissas como `.00` e unidade `mmWC` escapavam da classificação. O parser as reconhece; a confirmação do campo inteiro recupera o zero inicial perdido pelo detector. | A remoção mantém confirmação independente e separação comprovada entre número e unidade. |
| Q02 — Percentuais em válvulas | Leituras pequenas junto a símbolos eram perdidas ou reconhecidas em caixas grandes. A recuperação localiza componentes de texto e exige duas leituras concordantes, `%` explícito, tamanho de fonte e fundo compatíveis. | Somente os componentes limitados do texto entram na limpeza; linhas que atravessam a caixa continuam estáticas. As opções de remover valores e estados dinâmicos precisam estar ligadas. |
| Q03 — M/MOS e molduras | Caixas truncadas do detector cortavam a célula M, e a amostragem de fundo confundia preenchimento e borda. Uma célula compacta junto à unidade agenda OCR; seu formato sozinho não autoriza remoção. | A moldura longa, a unidade e os limites são preservados. O fundo cinza da célula removida assume a superfície interna do campo. |
| Q04 — Alertas e ponteiros | Limiares fixos e busca baseada apenas na cor deixavam alertas e ponteiros em imagens grandes. Os limiares acompanham a escala e os vasos podem ser reconhecidos pelas paredes paralelas. | Paredes, graduações e tubulações ficam protegidas; apenas o conteúdo dinâmico é limpo. |
| Q05 — Barra e título | Controles da faixa superior permaneciam ao lado do título. A limpeza da barra respeita o texto e a centralização translada os pixels originais das letras. | Não há troca de fonte nem reamostragem do título; preservações manuais bloqueiam a movimentação. A geometria final inclui o deslocamento para inventários e revisão. |
| Q06 — Contornos e manchas | O núcleo colorido era apagado sem todo o contorno antialias; amostrar o lado externo de um campo claro produzia manchas do cinza do canvas. A máscara abrange a borda conectada e usa cantos planos internos ao ícone para amostrar a superfície. | Tubulações e molduras longas, tags, unidades, limites e preservações manuais continuam protegidos. |
| Q07 — QA incompleto | O gate anterior avaliava principalmente cor e dimensões. A referência de origem agora verifica bordas estáticas, tinta numérica/dinâmica restante, valores pendentes e números classificados como rótulos. | `--inspect` salva os diagnósticos e termina com erro se o QA falhar. O preset Original e as preservações explícitas são respeitados. |

## Selos PSD/ESD/HIPPS

A limpeza dinâmica neutraliza por padrão a aparência colorida de acionamento. Selos com letras claras sobre vermelho recebem superfície neutra e letras escuras, com antialias; a identificação e a válvula permanecem. Um selo vertical perdido no OCR da página pode ser revisado em um recorte orientado, mas somente uma leitura explícita de PSD/ESD/HIPPS autoriza a classificação. A cor ou o formato isolados não determinam o identificador.

O preset Original, a opção **Manter cores dos selos** e preservações manuais mantêm a origem. Sessões que já salvaram a política de preservação continuam respeitando essa escolha. A neutralização é registrada no inventário e não representa uma inferência do estado operacional da instalação.

## Verificação e limites

A suíte comum passou com **195 testes unitários e um teste de CLI**; os **18 testes Python**, o contrato ONNX sintético e o gate de neutralidade também passaram. Os comandos de validação são `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, o contrato ONNX sintético e `python -m unittest discover -s tools`. O gate `python tools/check_neutrality.py --repo` verifica que as amostras privadas não entraram na árvore publicável.

O diagnóstico local `local_cleanup_audit` usa a mesma pasta e `HMI_TEST_EXPECT_PENDING` para conferir referências de pixels e leituras pendentes após a limpeza de ícones.

O diagnóstico local adicional `local_position_recovery` é ignorado por padrão. Para executá-lo, forneça `HMI_TEST_REVIEW_DIR` com uma pasta criada por `--inspect` e `HMI_TEST_EXPECT_POSITIONS` com a contagem revisada. Ele usa os modelos locais, a imagem recortada e a sessão dessa pasta. O fixture não é publicado.

Uma amostra bem convertida não comprova todos os documentos possíveis. O QA por referência limita a amostragem de campos e contornos e não substitui a conferência visual de símbolos e leituras não reconhecidos. Ampliação não recupera detalhe ausente na origem. As medidas históricas de desempenho da 4.0 não são uma nova medição desta rodada. A versão de distribuição e a aceitação remota estão em [Estado atual](ESTADO_ATUAL.md).

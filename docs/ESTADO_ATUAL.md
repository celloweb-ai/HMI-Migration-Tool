# Estado atual — HMI Migration Tool 4.1.2

Versão dos fontes: **4.1.2**, pipeline interno **14**. A rodada reúne as [correções de qualidade](QUALIDADE_4.1.2.md), os [19 itens de fluxo e fidelidade](FLUXO_E_FIDELIDADE_4.1.2.md) e a [preparação automática da revisão](PREPARACAO_AUTOMATICA_4.1.2.md). A interface neumórfica da 4.1 e as correções da [auditoria anterior](CORRECOES_AUDITORIA_4.1.1.md) permanecem na base.

## Comportamento atual

| Frente | Estado |
|---|---|
| Números e modos | Mantissas iniciadas por ponto/vírgula, mmWC, recuperação de dígitos truncados e M/MOS junto à unidade. A remoção exige confirmação e preserva unidades, limites e molduras. |
| Válvulas | Recuperação localizada de percentuais com duas leituras concordantes; máscara de componentes evita recortar o símbolo ou uma tubulação vizinha. |
| Alertas | Limpeza escalada de triângulos e contornos antialias, amostragem da superfície interna do campo e remoção de ponteiros dinâmicos preservando paredes e graduações. |
| Selos | PSD/ESD/HIPPS mantêm identificação e contornos; novas sessões mantêm suas cores originais. Políticas legadas continuam explícitas e reversíveis. |
| Título e geometria | Título preservado e centralizado por translação de pixels; controles da barra limpos. Faixas externas comprovadamente vazias acima do título são retiradas antes do encaixe proporcional, respeitando proteção manual. Crop, trim, título, rotação e letterbox integram a geometria final de revisão e inventários. |
| QA | Cores/dimensões mais referência de bordas estáticas, resíduos e números pendentes. A referência de percentuais acompanha a desconexão de ícones antes da limpeza numérica; a referência de bordas permanece anterior às remoções. |
| Sessões e cache | Pipeline 14 revalida análises antigas; decisões manuais e políticas de selos salvas continuam respeitadas. SHA-256, limites de cache e modo somente RAM mantidos. |
| Preparação e progresso | Confirmar recortes inicia OCR e ONNX habilitado, com foco primeiro e comparações liberadas por tela. Validação acompanha a fila; cancelamento, retomada, repetição de falhas e exportação reaproveitam resultados compatíveis. Modelo indisponível não impede OCR. |
| Distribuição | Receitas de portátil/MSI/Setup e CI Windows mantidos, com Rust 1.99.1 e dependências existentes. |

## Verificação e publicação

A suíte local passou com **233 testes unitários e um teste de CLI**, fmt, Clippy sem avisos, neutralidade e **18 testes Python**. A aceitação adicional de preparação automática usou OCR real e ONNX sintético: uma análise e uma inferência reaproveitadas em preparação, mudança de decisão e exportação, com PNG idêntico à prévia. Também passaram ONNX desligado, contrato inválido e invalidação da revisão por mudança do contrato. Audit e deny locais passaram com avisos de manutenção/licenças, usando a base de advisories já disponível; o CI consulta sua base no runner.

Os diagnósticos opcionais da rodada inicial usaram duas páginas de um documento local, sem incorporar PDFs, capturas ou pesos de cliente no Git. Veja [Qualidade 4.1.2](QUALIDADE_4.1.2.md) para método e limites. Os testes comuns foram compilados com `cargo test --workspace --locked --no-run` e executados em cópias dos binários para evitar bloqueios do linker no Windows; o CI executa o comando completo.

A release publicada anteriormente é a [4.1.1](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v4.1.1). O executável local 4.1.2 usado nos ensaios é uma compilação GNU; ele não substitui os artefatos oficiais MSVC aceitos pelo CI. Atualizar os fontes não publica automaticamente uma release, MSI/Setup nem cópias no Drive.

O [workflow Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml) registra a aceitação do SHA enviado. Mantém fmt, Clippy, testes, contrato ONNX, cargo-audit, cargo-deny, empacotamento/autoteste, neutralidade e instalação/desinstalação dos instaladores em runner descartável. Um resultado verde anterior não valida um commit novo. Consulte a execução correspondente ao commit desejado.

## Evidências históricas e limites

O benchmark da 4.0 reduziu a mediana de OCR de 41,663 s para 8,196 s em três rodadas locais, mantendo 43 tags e 21 valores da referência; PT-BR: 13/13 itens. São resultados históricos, sem novo benchmark comparável da 4.1.2. Veja [Validação 4.0](VALIDACAO_4.0.md) e [Validação da interface 4.1.0](VALIDACAO_4.1.md).

Doze testes são opcionais, incluindo OCR híbrido CPU, contrato ONNX, preparação isolada e diagnósticos de revisão fornecidos explicitamente. Os fixtures privados não integram o checkout nem o CI público. O modelo ONNX sintético testa integração e contrato, não a precisão de pesos de produção.

Não há nova matriz de GPU, ARM64 ou execução em Windows anterior ao requisito suportado. A auditoria limita a amostragem de campos e contornos e não certifica sozinha todo texto, símbolo ou pixel não reconhecido. A conferência visual continua necessária. Não há pesos de cliente na distribuição padrão; o gate de neutralidade examina a árvore atual e o pacote, sem eliminar objetos históricos do Git. WebP/GIF/EMF/WMF continuam fora do escopo (N16). Não foram adicionadas dependências Rust/Python.

A rodada de fluxo e fidelidade está documentada na [matriz dos 19 itens](FLUXO_E_FIDELIDADE_4.1.2.md). O smoke visual percorreu 20 estados pelos pré-requisitos do fluxo, sem gravar preferências; a validação interativa completa com operadores permanece pendente.

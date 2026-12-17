# Estado atual — HMI Migration Tool 4.1.1

Versão dos fontes: **4.1.1**, pipeline interno **10**. A rodada corrige os 23 findings da auditoria da 4.1.0: 3 P1, 17 P2 e 3 P3. A interface neumórfica da 4.1 é mantida. Cada correção e sua regressão estão em [Correções da auditoria](CORRECOES_AUDITORIA_4.1.1.md).

## Comportamento atual

| Frente | Estado |
|---|---|
| Fidelidade | Bounds PDF transformados pelo PDFium, com rotação/CropBox; composição alpha; restauração safety sem tinta vizinha e anterior à transformação de contraste. |
| Política safety | Selos/limites preservados por padrão; neutralização de selos separada da remoção de limites. |
| Identidade e cache | SHA-256 com reuso condicionado ao ChangeTime do SO; diretório e nomes exclusivos de miniaturas. |
| Sessões e tarefas | Troca transacional, importação com rollback, descarte de respostas antigas, OCR automático marca alterações e leitura/gravação compartilham limites. |
| Inventários | Round-trip inalterado conserva proveniência; ações de unidade corretas; XLSX lido por células com limites prévios. |
| Revisão e performance | Foco/sincronização pela geometria final; associações de tags sob demanda e em cache por revisão; exportação acumula apenas nomes. |
| Cancelamento | Verificações entre tiles e lotes rec-only; chamadas nativas já iniciadas podem precisar terminar. |
| Distribuição | Receitas de portátil/MSI/Setup versionadas; requisito de Windows mínimo comum; CI verifica payload e instala/testa/desinstala no runner. |

## Validação e distribuição

A suíte local do conjunto de correções passou com **176 testes unitários e um teste de CLI**, zero falhas, Clippy sem avisos e **18 testes Python**. O contrato ONNX sintético passou em execução separada. O portátil 4.1.1 passou no autoteste e no gate de neutralidade. A receita dos instaladores foi exercitada localmente sobre esse pacote: 711 arquivos do MSI conferidos e MSI incorporado no Setup idêntico. A instalação/desinstalação real pertence à aceitação do CI descartável.

O [workflow Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml) registra a aceitação do SHA enviado. Mantém Rust 1.99.1, fmt, Clippy, testes, cargo-audit, cargo-deny e aceitação do portátil. Acrescenta geração/validação de MSI/Setup e instalação/desinstalação em ambiente descartável. O artefato `HMI-Migration-Tool-Windows-x64` reúne os formatos e relatórios. Consulte a execução correspondente ao commit desejado; um resultado verde anterior não valida o commit novo.

As instruções estão em [Instaladores Windows](INSTALADORES_WINDOWS.md). A publicação de release/tag é separada da atualização dos fontes e dos artefatos do CI. Os relatórios dos pacotes identificam versão e hashes; a publicação deve usar esses mesmos arquivos aceitos.

## Evidências históricas e limites

O benchmark da 4.0 reduziu a mediana de OCR de 41,663 s para 8,196 s em três rodadas locais, mantendo 43 tags e 21 valores da referência; PT-BR: 13/13 itens. São resultados históricos, não uma nova medição da 4.1.1. Veja [Validação 4.0](VALIDACAO_4.0.md) e [Validação da interface 4.1.0](VALIDACAO_4.1.md).

Cinco testes opcionais dependem do PDF real ausente deste checkout. O fixture ONNX é sintético e não comprova precisão de pesos treinados de produção. Não há nova matriz de GPU, ARM64 ou execução em Windows anterior ao requisito suportado. O QA de cores/dimensões não certifica sozinho nitidez ou remoção semântica completa.

Não há pesos de cliente na distribuição padrão. O gate de neutralidade examina a árvore atual e o pacote; não elimina objetos históricos do Git ou artefatos antigos. WebP/GIF/EMF/WMF continuam fora do escopo aceito (N16). Não foram adicionadas dependências Rust/Python nesta rodada.

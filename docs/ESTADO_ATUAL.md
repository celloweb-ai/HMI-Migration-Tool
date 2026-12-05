# Estado atual — HMI Migration Tool 3.1.1

Retrato de **5 de dezembro de 2026**, atualizado após a conclusão do CI remoto. Os fontes do app **3.1.1** foram validados no commit [`2e6ffe5`](https://github.com/celloweb-ai/HMI-Migration-Tool/commit/2e6ffe550e3b9f59a4cf0b80b3cc397b77a1ad0a), com as correções da [auditoria técnica](AUDITORIA_3.1.1.md) comparadas à base 617b69a e ao executável 3.1.0. As alterações documentais posteriores registram esses resultados; não alteram a versão do app. Esta página não é um painel em tempo real.

## Recursos implementados

| Área | Estado na 3.1.1 |
|---|---|
| Plataforma/entradas | Desktop Rust, Windows 10/11 x64, offline. PDF, PNG/JPG/JPEG/BMP/TIF/TIFF e imagens raster de DOCX. |
| Seleção/recorte | Cartões, intervalos/filtro, molduras automáticas, ajuste manual e cópia de recorte. |
| Reconhecimento | Paddle PP-OCRv5 + OCRS/RTen, texto nativo PDF e decisões manuais; avisos de falha parcial. |
| OCR/cache | Reuso por pixels/texto/modelos/pipeline, independente da versão de interface. Motores compartilhados por revisão dos modelos. |
| Limpeza | Máscaras numéricas e heurísticas de status, bordas, controles e níveis conforme as opções. Preservação manual prioritária. |
| Segmentação v10 | Auxílio opcional em CPU, tiles sobrepostos, sessão/mapa em cache, Auto/Forçar/Desativado e confiança ajustável; limpeza de tinta sem repintar todo o campo. |
| Revisão | Dois painéis/comparação, divisória na imagem, zoom/navegação, título preservado e sliders com valor editável. |
| Saídas | JPG/PNG, TXT/XLSX opcionais, manifesto/instruções, falhas por tela e preservação de ZIP existente. Lote adaptado por estimativa de memória. |
| Persistência | Sessão .pivision com referências às origens, validação compartilhada e gravação atômica; histórico com orçamento estimado. |
| Revisão da origem | Tamanho/data invalidam análises e pixels antigos; sessões sem vínculo são revalidadas uma vez. |
| Resoluções | Full HD, 2K/QHD, 4K, 8K, PI Vision 3072×1806 e Experion 3702×1940. |

Os arquivos v10 estão no Git. Assets OCR/runtime adicionais são provisionados por hashes. Sem v10, o app mantém heurísticas; o pacote local o inclui. Real-ESRGAN é outro modelo opcional, fora do provisionamento padrão. Pesos/metadados v10 e versões das dependências foram preservados nesta auditoria.

## Limitações atuais

- Saída raster, sem SVG, vetorização/reconstrução de símbolos ou criação de objetos no PI Vision. Sem aprovação formal por elemento, lista mestra, project.toml ou conexão com PI Server/ambiente OT.
- DOCX fornece imagens raster incorporadas; sem renderização integral de Word ou suporte a DOC/WMF/EMF nesse fluxo.
- OCR, heurísticas e modelo podem deixar resíduos, confundir números/status e alterar contornos. As correções reduzem falhas reproduzidas; não garantem preservação perfeita em todas as telas.
- O QA Gate não verifica semanticamente todos os elementos. Confira a 100% e no arquivo exportado, mesmo com QA aprovado.
- Backend v10 em CPU, sem DirectML/GPU. Custo depende de resolução, documento, computador e cache. Métricas de treinamento não são benchmarks do app.
- Sessões não incorporam origens. A identificação usa tamanho/data; alterações que preservem ambos podem não ser detectadas por esse mecanismo.
- Histórico de 128 MiB e lote de 1 GiB são estimativas de dados/temporários, não limites da RAM total; um único estado/página pode exceder esses orçamentos.
- JPG tem limite de 2.000.000 bytes e qualidade mínima de 92. PNG evita perdas de compressão e o limite do JPG, sem recuperar detalhes perdidos.

## Validação e distribuição

| Evidência | Resultado verificado |
|---|---|
| Verificação local | Formatação e Clippy de todos os alvos, sem avisos, aprovados. |
| Suíte Rust local | 120 testes passaram, zero falhas; seis ignorados na suíte comum. Repetida e aprovada com o perfil release oficial. |
| Contagem local consolidada | 126 testes Rust distintos aprovados: 120 comuns, cinco com PDF e um contrato real ONNX. Repetições não são somadas. Os seis ignorados da suíte comum foram executados separadamente. |
| Contrato real v10 | Executado separadamente e aprovado: tensor, probabilidades, tiles parciais e cache. |
| Migração/cache OCR | Sessão antiga revalidada e vinculada à origem; segunda execução com cache em 17,24 ms de reconhecimento, mantendo 43 tags/21 valores e QA aprovado. Medição pontual com outras validações em paralelo. |
| Assets opcionais | Três testes Python aprovados: ausência, integridade e nomes de arquivos. |
| Tela real comparada | 43 tags e 21 valores marcados, QA aprovado com v10 ligado/desligado, título idêntico e borda verificada sem lacuna. Nenhuma leitura removida ganhou tinta e nenhuma preservada perdeu tinta nos recortes avaliados. Verificação pontual, sem medir precisão em todas as telas. |
| Cinco testes de PDF | Executados separadamente no perfil release oficial: cinco aprovados, zero falhas. Telas de separação MP, tratador eletrostático, vaso de flash, flotação e desidratação. |
| Interface | 20 estados do executável final capturados, sem erros reportados e sem gravar preferências. |
| Executável oficial | Autoteste direto aprovado: OCR, PDF sintético, lote, formatos, manifesto, bloqueios e cancelamento. |
| Pacote portátil | Distribuição local 3.1.1 gerada pelo empacotador, com aceitação do EXE, verificação de dependências PE, hashes dos assets e CRC do ZIP. Veja os relatórios locais de entrega; isso não cria uma release pública. |
| CI da base documental | [Execução 47413885081](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47413885081) aprovada em todas as etapas, incluindo provisionamento, testes, auditorias de dependências/licenças e pacote/aceitação. |
| CI da versão 3.1.1 | [Execução 47523052127](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127) do commit `2e6ffe5` concluída com sucesso em todas as etapas: provisionamento, assets, formatação, Clippy, suíte comum, contrato ONNX, auditorias de dependências/licenças, empacotamento, aceitação e upload. |
| Artefato do CI 3.1.1 | [HMI-Migration-Tool-Windows-x64](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127/artifacts/15934887372), conferido como disponível em 5 de dezembro de 2026. Expiração informada pelo GitHub: **5 de março de 2027**. |
| Release pública | A consulta ao GitHub em 5 de dezembro de 2026 confirmou a [v3.0.3](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v3.0.3) como a publicação mais recente no canal Releases. O pacote 3.1.1 está no artefato do CI acima. |

Relatórios/evidências locais ficam fora do Git. Documentos, sessões e imagens do cliente não entram no pacote. Testes que dependem desses materiais são opcionais no CI público; verificações locais estão na [auditoria](AUDITORIA_3.1.1.md).

Para obter a 3.1.1, entre no GitHub, baixe o artefato e extraia o ZIP portátil contido nele; depois extraia a pasta do aplicativo. O [README](../README.md#obter-o-pacote-311) detalha esse fluxo. Após a expiração, consulte [execuções posteriores](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml) ou gere o pacote a partir dos fontes.

Cada artefato contém o executável e os documentos do commit que o gerou. O pacote local e o pacote do CI podem ter hashes diferentes por compilador, plataforma de build ou documentação; confira o `SHA256SUMS.txt` e o `self-test.json` do próprio pacote. O digest do arquivo de artefato do GitHub também não é o SHA-256 do ZIP portátil interno. Para os textos mais recentes, consulte os Markdown da branch `main`.

Os links de aprovação acima ficam vinculados ao commit do app validado. Novos commits de documentação disparam novas execuções; acompanhe-as em [Actions](https://github.com/celloweb-ai/HMI-Migration-Tool/actions). A aprovação de `2e6ffe5` não deve ser atribuída automaticamente a um commit posterior.

## Documentação e reprodução

[README](../README.md), [manual rápido](../LEIA-ME.md), [guia](GUIA_DE_USO.md), [histórico](../CHANGELOG.md), [integração v10](SEGMENTACAO_ONNX_V10.md) e [auditoria](AUDITORIA_3.1.1.md) representam esta versão. O README de modelos aponta para o contrato canônico; o Prompt original permanece identificado como histórico.

Foram revisados os oito documentos Markdown do app: README, manual rápido, histórico, guia, estado atual, integração v10, auditoria e README de modelos. O nono Markdown rastreado, `runtime/licenses/data/windows_x64/BUILD_LICENSES/libjpeg_turbo.md`, é um texto legal de terceiro e mantém o conteúdo original. Não há manuais PDF, DOC/DOCX, ODT ou RTF rastreados. O empacotador copia os manuais e gera o inventário legal. Releases, evidências e caches são derivados locais.

Veja [src/](https://github.com/celloweb-ai/HMI-Migration-Tool/tree/main/src), [tools/](https://github.com/celloweb-ai/HMI-Migration-Tool/tree/main/tools) e o [workflow Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/main/.github/workflows/ci.yml). Os dois assets v10 usam atributo Git -text para preservar hashes no checkout Windows.

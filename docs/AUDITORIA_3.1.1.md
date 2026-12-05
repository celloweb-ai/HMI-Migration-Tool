# Auditoria técnica — HMI Migration Tool 3.1.1

Revisão de 5 de dezembro de 2026. Base de comparação: fontes `617b69a` e executável portátil 3.1.0. A auditoria percorreu importação, OCR e seus caches, segmentação, limpeza, geometria, revisão, histórico, sessões, exportação, empacotamento e documentação. Os pesos e metadados do modelo v10 e as versões das dependências foram preservados.

As correções foram publicadas no commit [`2e6ffe5`](https://github.com/celloweb-ai/HMI-Migration-Tool/commit/2e6ffe550e3b9f59a4cf0b80b3cc397b77a1ad0a). A [execução Windows 47523052127](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127) foi concluída com sucesso em todas as etapas, incluindo auditorias de dependências/licenças, empacotamento, aceitação do executável e upload do [artefato portátil](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127/artifacts/15934887372). Esta atualização documental registra o resultado efetivo dessa execução.

## Falhas corrigidas

| Prioridade | Condição e efeito anterior | Correção e cobertura |
|---|---|---|
| Alta | Um PDF/imagem substituído no mesmo caminho podia reutilizar regiões analisadas da origem anterior. | Páginas e prévias registram tamanho/data da origem; mudanças invalidam o OCR e o cache de pixels. OCR, reconhecimento manual e exportação conferem a revisão antes de aceitar resultados. Testes substituem arquivos reais. |
| Alta | Uma marcação manual podia manter o texto numérico antigo após a troca da origem. | Reassocia a decisão preservar/remover aos números do novo reconhecimento. Uma remoção sem correspondência continua pendente de revisão. Inclinação manual permanece. Testes cobrem origem identificada e sessão antiga. |
| Alta | Uma preservação manual com baixa confiança OCR podia perder prioridade para uma remoção sobreposta. | A decisão manual independe daquela confiança e prevalece na sobreposição. Regressão verifica separadamente o dígito preservado e o removido. |
| Alta | Uma subcaixa numérica válida, mas fora da região revisada, podia atingir outra área. | Aceita somente subcaixa relacionada à região e limita sua interseção. Regiões parcialmente fora do recorte usam a parte visível, incluindo proteções. |
| Alta | A classe dinâmica do modelo podia repintar o campo e criar manchas ou falhas na borda. | Separa componentes de tinta e franja, rejeita traços estruturais longos e conserva fundos neutros. Testa campo completo e máscara que cruza apenas parte da borda. |
| Média | A restauração estática da segmentação podia trazer de volta ruído anterior ao denoise ou resíduos removidos depois. | A referência de restauração usa os pixels filtrados; a confirmação geométrica inclui o filtro de pequenos componentes. Regressões cobrem denoise, OCR e alarmes. |
| Média | A CLI de inspeção e a interface usavam leitores de sessão distintos, com validações diferentes. | Um módulo compartilhado limita a leitura a 128 MiB e valida versão, recorte, caixas, ângulo e confiança. A gravação transmite JSON por buffer, sincroniza o arquivo e substitui o destino de forma atômica. Teste Windows mantém o projeto anterior quando o destino está bloqueado. |
| Média | Desligar a remoção numérica ainda podia deixar a exportação bloqueada por máscaras genéricas inativas. | O bloqueio acompanha a opção global; teste exporta a mesma região com a remoção desligada. |
| Média | O carregamento raster da exportação herdava o limite de altura da prévia. | Exportação usa o limite de lado de 16.000 px, preservando os limites de pixels/alocação. Regressão conserva dimensões e pixels de uma imagem de 7.000 px de altura. |
| Média | Uma falha de inicialização de motor OCR ficava memorizada por toda a execução, e trocar os modelos não recarregava o motor. | Cache por revisão dos modelos, compartilhamento de instância e nova tentativa após dois segundos em falhas. O ambiente ONNX guarda apenas inicializações bem-sucedidas. Testes verificam substituição, reuso e recuperação. |
| Média | Falha de um motor podia produzir reconhecimento parcial sem aviso na página. | Registra motor e falha nos avisos; o resultado degradado continua fora do cache persistente. A inspeção inclui esses avisos e tempos por etapa. |

## Qualidade e conflitos de processamento

Decisões manuais de preservar, opções globais e remoções confirmadas continuam sendo entradas distintas. A segmentação acrescenta informação; uma previsão estática não deve restaurar uma remoção confirmada, e uma previsão de modo não autoriza apagar um candidato numérico desmarcado. Os testes exercitam esses conflitos, incluindo máscaras de proteção que cruzam o recorte.

A proteção de linhas da nova limpeza foi ajustada após uma regressão: a diferença entre fundo do campo e canvas podia unir um dígito isolado a uma linha falsa. O limiar usado na distância RGB agora acompanha o contraste da seleção de tinta. O caso permanece na suíte. A comparação ampliada também identificou um segundo conflito: excluir pixels protegidos pelo modelo antes de formar componentes fragmentava bordas. A conectividade agora usa a geometria completa, e a proteção semântica é aplicada na decisão de pintar; uma regressão cobre a borda parcialmente protegida.

O título continua fora da área de inferência detectada. Esta versão mantém os controles de comparação na imagem, navegação, sliders e geometria já implementados. Não aplica um novo filtro global de desfoque nem altera os pesos do v10.

## Recursos e desempenho

| Área | Mudança | Evidência e limite |
|---|---|---|
| Pixels da prévia | Original compartilhado por `Arc`; cache inclui revisão da origem. No recorte não há imagem normalizada duplicada. | Testes verificam identidade do armazenamento e recarga após substituição. |
| Interface | Ajustar filtros reutiliza pixels/textura do original quando a origem permanece. | Reduz conversão RGB e envio de textura repetidos; não é uma promessa de taxa de quadros. |
| Diagnóstico ONNX | A imagem colorida da máscara só é construída quando um trace foi solicitado. | Prévia e exportação comuns usam o caminho sem trace. |
| Histórico | Até 20 estados com orçamento estimado de 128 MiB; preserva ao menos um estado. | Teste verifica descarte dos estados antigos e restauração do caminho da sessão. Não é um limite de RAM do processo. |
| Sliders | Agrupa mudanças do mesmo controle/gesto, incluindo confiança ONNX; encerra ao soltar, trocar controle ou ação discreta. | Regressão cobre mudança de controle, reset e intervalo. Evita copiar todo o projeto a cada quadro do slider ONNX. |
| Miniaturas | Contabiliza o uso incrementalmente; varre diretório no início, a cada 64 gravações ou ao ultrapassar o orçamento. | Em 120 miniaturas, no máximo três varreduras, em vez de uma por gravação. Orçamento continua 256 MiB/5.000 arquivos, reconciliado entre processos periodicamente. |
| Reconhecimento persistente | Chave usa pipeline, pixels, texto PDF e modelos; remove a versão de interface do app. | Atualizações de interface deixam de descartar reconhecimento válido. A mudança da chave nesta versão causa uma migração inicial do cache. |
| Exportação | Até quatro tarefas, respeitando CPUs e orçamento estimado de 1 GiB por lote. | Imagens grandes reduzem o paralelismo; uma página individual sempre progride. A estimativa não inclui toda a memória do processo/runtime e pode ser excedida por uma única página. |

O custo da primeira análise depende da tela. Os tempos de `--inspect` incluem geração de PNGs, traces e variantes de limpeza; não devem ser divulgados como tempo exclusivo de OCR. A otimização anterior dos kernels OCR permanece; esta auditoria não muda o algoritmo de reconhecimento nem usa redução de resolução para acelerar a limpeza.

Na página de validação, a migração de uma sessão antiga refez o reconhecimento e gravou a revisão da origem. A repetição reutilizou o cache em 17,24 ms de reconhecimento, mantendo 43 tags, 21 valores selecionados e QA aprovado. A primeira análise levou 52,72 s nessa execução com outras validações em paralelo. É uma observação de caminhos frio/cache, não uma comparação controlada de velocidade contra a 3.1.0. A saída sem segmentação permaneceu idêntica em pixels à base; com v10, a borda antes fragmentada passou na checagem de continuidade e na inspeção ampliada.

## Verificações

- Formatação e Clippy de todos os alvos, sem avisos.
- 120 testes Rust comuns aprovados; seis testes dependentes de recursos permanecem ignorados nessa execução.
- Cinco testes opcionais de PDF executados separadamente e aprovados, no perfil release oficial (182,84 s para os cinco testes nessa execução; não é uma medição exclusiva de OCR).
- Contrato real do ONNX executado separadamente e aprovado: entrada RGB/NCHW, probabilidades, tiles parciais e cache.
- Total local: **126 testes Rust distintos aprovados** (120 comuns + cinco de PDF + um contrato ONNX), sem somar repetições. Os cinco testes de PDF dependem de um documento local e não rodam no CI público.
- Três testes Python de assets opcionais aprovados.
- CI de referência aprovado: provisionamento online/offline, testes de assets, formatação, Clippy, suíte Rust comum, contrato real ONNX, auditorias de dependências/licenças, build, empacotamento, aceitação e upload do artefato.
- Testes e comparação com documentos reais, interface e pacote portátil são registrados no [estado atual](ESTADO_ATUAL.md#validação-e-distribuição).

Foram conferidos também mecanismos existentes que não precisaram ser reescritos: publicação atômica de ZIP sem sobrescrever o anterior, tratamento de lote parcial e cancelamento, limites e normalização de membros DOCX, hashes dos assets, preservação de bytes no checkout Windows e inclusão de licenças no pacote. A leitura/gravação duplicada de sessões foi removida; imports e caminhos de uso foram verificados pelo Clippy de todos os alvos. Não houve remoção indiscriminada de código de compatibilidade ou alteração de licenças históricas.

## Limites e reprodução

A identificação da revisão de origem/modelo usa tamanho e data de modificação; uma alteração deliberada que preserve ambos pode não ser detectada por esse mecanismo. O cache OCR também considera pixels e texto de entrada. Não há monitoramento contínuo dos arquivos, nem incorporação deles na sessão.

O QA Gate e a contagem de tinta em regiões conhecidas não medem precisão semântica de todas as telas. OCR, modelo e heurísticas continuam sujeitos a resíduos, omissões e alterações de contorno fora da amostra. Confira a 100% e no arquivo exportado. A auditoria não certifica ausência de bugs, desempenho fixo, vetorização, GPU ou integração com um PI Server.

Com os assets provisionados, execute os comandos na raiz:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --locked real_model_contract_probabilities_and_cache -- --ignored
python -m unittest discover -s tools -p test_optional_assets.py
```

Para os cinco testes opcionais de documentos, defina `HMI_TEST_PDF` para o PDF de validação compatível e execute `cargo test --release --locked ocr::tests::validate_ -- --ignored --test-threads=1`. A validação adicional usa o perfil release oficial, com kernels OCR otimizados; a suíte comum também é repetida nesse perfil. Um harness experimental com otimização 2 e LTO desligado apresentou falhas de serialização e foi descartado; seu resultado não é contado como aprovação. O app portátil usa o perfil release normal. Os documentos de teste não acompanham os fontes públicos. Evidências, sessões e imagens de documentos reais ficam em `evidence/`, fora do Git e dos pacotes. Os comandos de inspeção, autoteste e captura da interface estão no [README](../README.md#desenvolvimento-e-verificação).

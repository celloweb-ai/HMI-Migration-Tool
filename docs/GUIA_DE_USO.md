# Guia de uso — HMI Migration Tool 4.1.2

O app prepara fundos raster e um inventário separado para recriar sobreposições. O fluxo tem quatro etapas: **Selecionar telas → Delimitar → Revisar → Exportar**. O perfil fixo do app é **3072 × 1806 px**, com proporções preservadas e margens quando necessárias. A dimensão descreve o perfil escolhido para o aplicativo; não representa certificação de todo servidor PI Vision.

## 1. Selecionar telas

Use **Adicionar arquivos** ou arraste e solte um PDF, um DOCX ou imagens PNG/JPG/JPEG/BMP/TIF/TIFF. Um documento ocupa sua sessão; um lote de imagens pode ser acrescentado. DOCX importa mídia raster decodificável, respeitando recorte, rotação e espelhamento de cada ocorrência. Uma importação rejeitada preserva o projeto aberto. WebP, GIF, EMF e WMF permanecem fora do escopo.

Marque as telas desejadas na fila. Inspecione as miniaturas, use busca/filtro e seleção em massa quando precisar. Intervalos referem-se às posições exibidas. É possível excluir uma tela individual do lote. Use **Delimitar telas** para avançar.

## 2. Delimitar

Confira a moldura de cada tela, incluindo o título e os selos. Use **Detectar molduras do lote**, as alças livres ou **Usar página inteira**. Em **Precisão e inclinação**, edite coordenadas em px/% e corrija uma inclinação excepcional. Não há trava 16:9 nem botão separado de remover bordas brancas. A análise de margens continua na sugestão automática.

**Copiar recorte para selecionadas** aplica coordenadas normalizadas às telas selecionadas; confira fontes com dimensões diferentes. **Retirar interface da estação** remove barras e bordas reconhecidas, preservando o título. O título é centralizado usando os pixels da origem. Uma área Proteger na faixa impede sua movimentação. Faixas externas comprovadamente vazias acima do título são retiradas antes do enquadramento proporcional; margens necessárias à proporção continuam. Use **Confirmar recortes** para aceitar o lote e iniciar sua preparação.

## 3. Revisar

**Confirmar recortes** abre esta etapa e prepara automaticamente as telas selecionadas. A tela em foco tem prioridade. Cada comparação fica disponível assim que sua tela termina; o restante continua em segundo plano. O progresso mostra quantas telas estão prontas e se foi usada segmentação ONNX ou a alternativa heurística.

**Cancelar preparação** preserva os resultados concluídos; **Retomar preparação** continua os pendentes. Uma falha identifica a tela e oferece **Tentar novamente**. Voltar e avançar com os mesmos recortes reaproveita o OCR e as análises compatíveis. Confirmar um recorte alterado refaz as dependências somente daquela tela. Abrir uma sessão também reaproveita OCR compatível, reconstituindo a comparação quando necessário.

**Validar e continuar** acompanha o trabalho já enfileirado e valida o QA da revisão preparada, sem repetir OCR ou segmentação válidos. Uma pendência impede o avanço e direciona à tela/região correspondente. Corrija-a e repita a validação. Alterações de origem, recorte, modelo ou política precisam aparecer na revisão antes da exportação.

A comparação antes/depois compartilha enquadramento e zoom sincronizado por padrão. Botões junto às imagens oferecem zoom, ajuste à janela, ampliação e modo alternativo. Arraste a divisória para revelar as camadas; arraste o fundo ou use o botão do meio para navegar.

A remoção de leituras exige confirmação numérica. Clique numa caixa para preservar, corrigir o texto/tipo, reexecutar OCR local ou separar unidade e valor. Desenhe regiões de remoção ou **Proteger** no original. Proteger tem prioridade e pode ser desfeito. Unidades, tags, título, selos e limites são protegidos normalmente. Remover uma unidade é uma decisão na própria região.

Indicadores dinâmicos e molduras de alarme detectadas têm revisão contextual. Uma cor ou forma ambígua exige conferência; preservar a região é uma decisão válida. PSD/HIPPS/ESD conservam suas cores em novas sessões. O QA não interpreta estado operacional.

**Ajustes Avançados** oferece **Tratar imagem degradada**, com bilateral conservador de 15%, e uma cor personalizada. Deixe o tratamento desligado em fontes limpas. Não são oferecidos sliders técnicos de nitidez, Dark-Boost, uniformização ou uma paleta monocromática global em novos projetos. Um novo perfil de realce de texto desfocado permanece condicionado à validação em amostras típicas.

A chave **Segmentação ONNX · Ligado/Desligado** aparece quando há modelo local válido. O limiar é fixo em 95%; OCR é independente. Sem modelo, o fluxo usa heurísticas e informa o estado nos detalhes. Consulte o [contrato ONNX](SEGMENTACAO_ONNX.md).

Sessões antigas preservam efeitos explícitos, incluindo placeholders, neutralização de selos e acabamentos. A lista **Ajustes legados preservados nesta sessão** informa o que continua alterando a imagem. **Restaurar ajustes** volta aos padrões atuais num único passo de desfazer; navegar entre etapas não cria edição.

O menu **Inventário** exporta CSV UTF-8, XLSX ou JSON separadamente do ZIP. Cada ocorrência de tag mantém sua associação de valor/unidade e coordenadas finais. Preserve os IDs, `source_*` e `geometry` ao editar. A reimportação valida o arquivo inteiro; rejeição/cancelamento não alteram a revisão, o histórico ou o resultado de exportação anterior. Veja [templates](../templates/README.md).

## 4. Exportar

Confira quantidade, perfil, aparência e formato no resumo. **PNG sem perdas** é o padrão; **JPG com qualidade fixa de 95** é a única alternativa. O ZIP contém exclusivamente as imagens selecionadas. Altere a seleção retornando à primeira etapa.

Use **Exportar ZIP**, escolha o destino e acompanhe o progresso. Cancelar o seletor ou uma falha de gravação permite tentar novamente. Durante a tarefa, os controles ficam bloqueados contra disparos duplicados. O resultado informa formato, dimensões, caminho e falhas efetivamente produzidos. **Abrir pasta de destino** mostra o pacote.

Depois de editar o projeto, o ZIP anterior continua identificado como histórico e a configuração atual aparece como ainda não exportada. A prévia e o PNG exportado usam o mesmo pipeline. JPG pode apresentar diferenças de compressão.

## Sessão, navegação e privacidade

**Arquivo** reúne abrir/salvar sessão, nova sessão, desfazer e refazer. Ctrl+S salva; Ctrl+Z desfaz; Ctrl+Y ou Ctrl+Shift+Z refaz; Ctrl+Enter executa a ação principal. Tab/Shift+Tab e Espaço/Enter operam os controles com foco visível. F1 abre Ajuda. Idioma/tema ficam em Preferências; demonstração e informações ficam em Ajuda.

Uma sessão `.pivision` referencia os documentos originais e não os incorpora. Reabrir revalida fonte, recortes e etapa. Sessões antigas sem aprovação exigem conferência do enquadramento; análises antigas são refeitas sem apagar escolhas manuais. Resolução legada migra para o perfil fixo e coordenadas finais são recalculadas.

O processamento é local. Privacidade permite cache somente RAM ou limpeza dos caches conhecidos, preservando documentos, sessões e inventários. O cancelamento é cooperativo entre tiles/lotes; uma chamada nativa em andamento pode precisar terminar. DirectML e qualidade de modelo treinado exigem ensaios separados; não há aceitação de GPU nesta rodada.

Para desbloqueio do portátil, veja [Manual rápido](../LEIA-ME.md). Para testes, limites e publicação, veja [Estado atual](ESTADO_ATUAL.md) e a [matriz desta rodada](FLUXO_E_FIDELIDADE_4.1.2.md).

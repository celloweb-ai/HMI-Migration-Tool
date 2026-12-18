# Guia de uso — HMI Migration Tool 4.1.3

## 1. Selecionar telas

Use Adicionar arquivos ou arraste um PDF, DOCX com mídia raster ou PNG/JPG/JPEG/BMP/TIF/TIFF. O seletor abre com todos os formatos aceitos. Marque as telas na fila; busca e seleção em massa ajudam em lotes. Um documento ou um lote de imagens por sessão. TIFF multipágina é recusado com orientação para separar quadros. Uma importação rejeitada preserva o projeto.

## 2. Delimitar

Confira a sugestão de moldura, ajuste as alças ou use página inteira. Inclua o título. Copiar recorte usa coordenadas normalizadas: confira fontes diferentes. Precisão/inclinação é uma exceção; não há trava 16:9 ou seletor de resolução.

Confirmar recortes valida as origens e os recortes, abre a revisão e inicia automaticamente a preparação. O título é mantido e centralizado; barras da estação e faixas externas comprovadamente vazias são retiradas antes do encaixe proporcional. Uma região Proteger tem prioridade.

## 3. Revisar e exportar

A tela em foco é preparada primeiro. Cada comparação pronta pode ser revisada enquanto o restante do lote continua. O progresso mostra telas prontas e a fase real: Reconhecendo texto (OCR), Reutilizando OCR ou Preparando comparação. Cancelar preserva o concluído; Retomar preparação e Tentar novamente recuperam somente o necessário.

Antes/depois usam a mesma geometria. Zoom sincronizado é o padrão. Arraste a divisória para revelar as camadas e o fundo para navegar. Ampliação e controles ficam nas imagens.

Precisam de revisão filtra pendências; Todos os elementos permite consultar os demais. Revisar próximo percorre esta tela ou as selecionadas. Cada linha identifica o item e o destaque correspondente. Manter na imagem conserva o conteúdo. Confirmar retirada autoriza a limpeza dentro das regras de proteção. Selecionar área na imagem seleciona várias caixas, sem alterar pixels. Decisões por categoria ficam separadas das ações individuais.

Leituras confirmadas são retiradas conservando unidades. Tag e unidade desta leitura corrige associações. Proteger e decisões manuais têm prioridade. PSD acionado e estados vermelhos de bombas são neutralizados preservando letras; indicadores de nível ficam vazios com contornos e graduações mantidos. Cores e formas ambíguas continuam exigindo conferência visual.

Tratar imagem degradada aplica redução conservadora de ruído quando solicitado. Deixe desligado em fontes limpas. Efeitos legados são identificados; Restaurar ajustes é reversível. A integração opcional de segmentação foi retirada; ONNX Runtime e modelos Paddle são componentes do OCR.

Use **Exportar ZIP**. O app acompanha a fila e valida pendências, origem, política e QA; um bloqueio leva à tela/região afetada. Depois da aprovação, escolha o destino. O pacote contém **PNG sem perdas + JPG de qualidade 100 por tela e Tags.xlsx consolidado**, em **3072 × 1806 px** com proporções preservadas. Não há quarta etapa ou seletor de formato.

Cancelar o destino ou uma falha permite tentar novamente. A tarefa bloqueia disparos duplicados. O relatório mostra o caminho e as telas efetivamente exportadas; Abrir pasta de destino mostra o pacote. Depois de editar, o resultado anterior fica identificado como histórico. PNG e prévia têm os mesmos pixels; JPG continua com perdas.

## Inventário, sessão e privacidade

Tags.xlsx acompanha o ZIP automaticamente. O inventário secundário CSV/XLSX/JSON permite editar regiões; preserve identidades, revisão e geometria. Arquivos schema 1 precisam ser reexportados. `unit`, `value` e `policy_action` são colunas derivadas. Veja [templates](../templates/README.md).

Arquivo reúne sessões e desfazer/refazer. Ctrl+S salva; Ctrl+Z desfaz; Ctrl+Y refaz; Ctrl+Enter executa a ação principal. F1 abre ajuda; Preferências reúne idioma/tema. Sessões referenciam as origens, sem incorporá-las. Retomar revalida recortes e análises; a antiga etapa 4 retorna à revisão.

Privacidade permite somente RAM ou limpeza dos caches conhecidos, conservando arquivos salvos explicitamente. Cancelamento é cooperativo entre chamadas nativas. DirectML é opcional; esta rodada não certifica GPU ou todos os pixels de documentos reais.

Veja [desbloqueio do portátil](../LEIA-ME.md) e [estado e validação](ESTADO_ATUAL.md).

# Revisar e exportar um projeto

Estas instruções se aplicam ao pipeline 34. Para validar texto, função, posição e remoção, consulte [Cobertura do OCR](COBERTURA_OCR.md).

## Conferir a origem

Abra a imagem, o PDF ou o DOCX e confira a quantidade de telas. Uma página de PDF com imagens múltiplas ou elementos sobrepostos começa inteira para delimitação manual. A referência geométrica é a página como renderizada. Aumentar a saída não recupera detalhes ausentes do raster.

Na etapa de recorte, **Sugerir recorte da figura** procura uma imagem principal separada das imagens menores. A sugestão inclui as sobreposições que o PDF exibe dentro dos limites da figura. Verifique legendas, margens e telas vizinhas antes de confirmar. **Usar página inteira** recupera a folha completa. **Ctrl+Z** restaura o recorte anterior.

Em DOCX, cada ocorrência de figura tem seu próprio número, recorte e transformação. A primeira tela importada registra detalhes dos descartes. Confira os avisos antes de seguir. Um vínculo ausente ou uma figura VML requer conversão na origem. Estrutura truncada e TIFF multipágina são recusados. Separe os quadros em arquivos individuais antes de importar.

Uma borda com maioria absoluta da mesma cor opaca fornece o fundo para transparência. Quando ela não existe, o fundo é branco. O aviso mostra o RGB usado. Verifique a legibilidade. Prefira um arquivo sRGB opaco quando a transparência ou o perfil determinar o significado de um símbolo.

## Resolver pendências

1. Confirme cada recorte e aguarde a análise. Se o OCR foi interrompido ou ficou incompleto, repita a análise. Se a origem mudou, confira novamente os recortes e as decisões.
2. Compare a prévia normalizada com a fonte. Confira identificadores, unidades, textos de engenharia, alarmes, limites fixos e circuitos. Uma cor isolada não determina a função de um símbolo.
3. Use **Confirmar componente estático** somente quando o componente indicado fizer parte da referência estática. A confirmação vale para os pixels conectados daquela ocorrência e geometria. Para retirar um resíduo, confira também os contornos vizinhos após a limpeza. Desfaça a edição se houver perda.
4. Em **Ajustes do lote**, escolha a resolução e aplique a mudança ao lote. O padrão permanece 3072 × 1806. As alternativas são 3702 × 1940, 3840 × 2160, 2560 × 1440, 1920 × 1200, 1920 × 1080 e 1908 × 1032. Diferencie o monitor de 1920 × 1200 da área útil de 1908 × 1032. O encaixe preserva as proporções. Sessões antigas mantêm o padrão até uma escolha explícita.
5. Escolha **Validar e continuar** ou **Continuar com avisos**. Para revisar antes, use **Revisar avisos**. Você pode exportar o lote mesmo com ocorrências pendentes ou uma reprovação no QA. Salve o projeto na etapa **Exportar** se também quiser usar a linha de comando.

Em **Corrigir análise**, escolha **Valor** para pesquisar uma associação pelo texto ou pelo identificador com #. Se a documentação distinguir a variável de processo (PV) do valor de referência (SP), informe a função de cada leitura. Em caso de dúvida, mantenha **Não informada**. A associação não confirma uma remoção.

Quando a normalização de preenchimentos falha, a prévia mantém a imagem sem as edições desse passe e indica o aviso. A exportação usa essa mesma imagem. Verifique cada área em escala suficiente. Uma leitura branca pode deixar fragmentos na placa escura. Compare também os ícones da estação, os rótulos das linhas e os cabeçalhos antes de liberar o lote.

## Interpretar os avisos

Um aviso de cor residual, contorno, preenchimento ou limite de amostragem não exclui a tela do ZIP. Pendências regionais, inclusive de análise, permanecem na fila. Exportar não confirma a classificação, não autoriza novos apagamentos e não altera a situação no QA. A revisão de engenharia continua necessária antes do uso operacional.

A preparação precisa terminar. Se a origem mudou, o OCR está incompleto ou o recorte perdeu a confirmação, refaça a etapa indicada. Um pedido ativo de apagar uma área numérica sem prova ou sem separar a unidade exige correção. Uma região pendente preservada pode seguir para o ZIP. O cancelamento, o destino já existente e os erros de leitura ou gravação mantêm o tratamento anterior.

## Conferir o ZIP

O PNG é a referência de pixels. O JPG de qualidade 100 usa compressão com perdas. Para omiti-lo, marque **Omitir a cópia JPG com perdas** antes de aprovar. A planilha **Tags.xlsx** mantém as 14 colunas de **Tags**. A coluna do arquivo JPG fica vazia quando a cópia foi omitida. A aba **Ocorrências** vincula a linha da primeira aba ao PNG e aos identificadores da tag, da leitura e da unidade. A sexta coluna contém PV ou SP quando informado. Uma tag ligada a duas leituras gera duas linhas. Confirme as associações e o papel de cada valor no documento de engenharia.

Uma sessão salva na etapa **Exportar** com a revisão vigente pode ser exportada pelo terminal, inclusive com avisos.

```powershell
.\HMI_Migration_Tool.exe --session .\revisao.pivision --export .\resultado.zip
```

Use o mesmo ambiente e um nome de destino livre. A CLI verifica a sessão, a identidade da revisão e a qualidade da saída. Quando o ZIP é gravado, o relatório em JSON conta as telas com avisos em `qa_warning_screens` e informa os motivos por tela em `warnings`. O campo `failed` conta apenas telas que não foram exportadas. O comando `--inspect` continua retornando erro e gravando o diagnóstico quando a inspeção reprova. O identificador de revisão detecta mudanças e não autentica o revisor. Em caso de divergência, reabra na interface, valide e salve novamente. Preserve o original antes de migrar uma sessão.

A validação automatizada não comprova continuidade de todas as linhas nem a classificação de todo estado operacional. Revise as telas no ambiente de destino antes da implantação.

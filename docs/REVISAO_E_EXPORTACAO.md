# Revisar e exportar um projeto

Estas instruções se aplicam ao pipeline 41. A normalização usa regras gerais sobre as evidências visuais e textuais da tela. Funciona sem inventário e sem referências por página. Listas externas de ocorrências esperadas servem apenas para uma aferição complementar depois da análise. Veja [Cobertura do OCR](COBERTURA_OCR.md).

## Conferir a origem

Abra a imagem, o PDF ou o DOCX e confira a quantidade de telas. Uma página de PDF com imagens múltiplas ou elementos sobrepostos começa inteira para delimitação manual. A referência geométrica é a página como renderizada. Aumentar a saída não recupera detalhes ausentes do raster.

Na etapa de recorte, **Sugerir recorte da figura** procura uma imagem principal separada das imagens menores. A sugestão inclui as sobreposições que o PDF exibe dentro dos limites da figura. Verifique legendas, margens e telas vizinhas antes de confirmar. **Usar página inteira** recupera a folha completa. **Ctrl+Z** restaura o recorte anterior.

Em DOCX, cada ocorrência de figura tem seu próprio número, recorte e transformação. A primeira tela importada registra detalhes dos descartes. Confira os avisos antes de seguir. Um vínculo ausente ou uma figura VML requer conversão na origem. Estrutura truncada e TIFF multipágina são recusados. Separe os quadros em arquivos individuais antes de importar.

Uma borda com maioria absoluta da mesma cor opaca fornece o fundo para transparência. Quando ela não existe, o fundo é branco. O aviso mostra o RGB usado. Verifique a legibilidade. Prefira um arquivo sRGB opaco quando a transparência ou o perfil determinar o significado de um símbolo.

## Revisar a tela atual

1. Confirme os recortes e acompanhe a preparação. Você pode revisar uma tela assim que a comparação estiver pronta. Se o OCR foi interrompido, use **Retomar preparação** na barra inferior, mesmo com a revisão recolhida. Enquanto o processamento estiver ativo, **Validar após a preparação** solicita a validação assim que o lote estiver pronto.
2. Compare **Original** e **Normalizada** em **Dois painéis**. Confira identificadores, unidades, textos de engenharia, alarmes, limites fixos e circuitos. Uma cor isolada não determina a função de um símbolo.
3. Use **Mostrar revisão** para abrir a lateral. **Pendências desta tela** conta separadamente decisões e avisos técnicos. Selecione uma decisão para ver o destaque na original. **Anterior** e **Próxima** percorrem as decisões da tela atual, nas direções disponíveis.
4. Em **Corrigir análise**, confira o texto e a classificação. No rodapé do painel, escolha como o elemento deve ficar na normalizada. **Manter na imagem** conserva o elemento. **Remover da imagem** retira a leitura ou o estado dinâmico. Elementos protegidos não podem ser removidos. Se o QA localizar um componente colorido, a escolha vale apenas para aquele componente e aquela geometria.
5. Aguarde a atualização da prévia. Confira a unidade, a moldura e os símbolos próximos. Use **Ctrl+Z** se a decisão tiver afetado outro elemento. Em **Ver elementos detectados**, reabra uma região para conferir a decisão aplicada. A ação inversa só aparece quando a alteração é permitida.

Se a origem mudou, confira o recorte e as ocorrências apontadas no aviso. O aplicativo só recupera uma decisão anterior quando identifica a mesma ocorrência sem ambiguidade. **Reclassificado pelo OCR** indica uma alteração automática. Confira a nova prévia antes de decidir se precisa intervir.

Para conferir uma regra da estação, escolha **Verificar candidatos no lote**. Clique em cada resultado para destacá-lo na original sem aplicar o rascunho. Alterar a regra exige verificar os candidatos novamente. Corrija regras inválidas ou use **Descartar prévia** para voltar à fila.

## Resolver um bloqueio de remoção

Uma solicitação ativa para apagar uma leitura numérica impede a exportação se o aplicativo não conseguir confirmar a área dos dígitos ou separá-los da unidade. **Revisar bloqueio** abre a ocorrência indicada. Compare o campo inteiro com a origem antes de escolher.

- Para conservar **12,5 bar** por inteiro, escolha **Manter na imagem**.
- Para retirar somente **12,5**, confira o tipo **Valor**, use **Separar valor e unidade** e verifique se a prévia preserva **bar**. Escolha **Remover da imagem** quando a separação estiver confirmada e o comando disponível.
- Se o limite do número continuar incerto, confira o texto e a classificação ou mantenha o campo inteiro. Preserve a unidade no texto reconhecido. Ajustar o vínculo de inventário não comprova onde estão os dígitos.

Aguarde o novo resultado e valide o lote. Se **Revisar bloqueio** reaparecer, confira a ocorrência indicada. Corrigir um item não garante que todas as telas estejam prontas para exportação.

## Resolver um bloqueio por dano à imagem

**Dano à imagem · exportação bloqueada** indica perda total ou parcial de uma unidade, alteração de pixels protegidos ou dano a um contorno estático. O bloqueio vale para o lote inteiro, inclusive se houver avisos comuns em outras telas.

Abra a tela indicada e amplie a comparação. Confira as letras da unidade, a borda e as linhas vizinhas. Se uma edição causou a perda, desfaça-a. Se a remoção atingir uma unidade, mantenha o elemento ou corrija a separação. Confira o recorte, aguarde a nova preparação e valide o lote outra vez. Se o dano persistir, registre a origem e a região afetada para investigação.

## Conferir dados e vínculos

A retirada de uma leitura da imagem preserva o dado original associado à tag em **Tags.xlsx**. Em **Vínculos do inventário · opcional**, pesquise por texto ou por # seguido do identificador. Se a documentação distinguir a variável de processo (PV) do valor de referência (SP), informe a função de cada leitura. Em caso de dúvida, mantenha **Não informada**. **Aplicar vínculo** altera somente o inventário.

Aplique ou descarte o rascunho antes de importar ou exportar o inventário. O inventário de revisão aceita correções de texto, tipo e posição. As colunas `unit` e `value` são informativas. Depois de novo reconhecimento na mesma origem e no mesmo recorte, o aplicativo só transfere um vínculo automaticamente se houver uma correspondência única de tipo, texto e caixa.

Se faltar a leitura de origem, confira a associação antes de usar **Descartar vínculo sem leitura**. Esse comando retira somente o vínculo selecionado. As regiões e as demais associações permanecem intactas. **Ctrl+Z** desfaz a alteração.

Se a revisão de uma tela com correções mudar durante a importação, o aplicativo rejeita as alterações em conjunto. Confira a revisão corrente e exporte outro inventário para aplicar as correções. As telas que concluíram a preparação sem receber correções mantêm o resultado.

## Conferir a preparação e os avisos

Em **Ajustes do lote**, escolha a resolução e confira o tom de cinza do fundo. **Aplicar ao lote (N)** estende a alteração às N telas selecionadas. O padrão permanece 3072 × 1806. As alternativas são 3702 × 1940, 3840 × 2160, 2560 × 1440, 1920 × 1200, 1920 × 1080 e 1908 × 1032. Diferencie o monitor de 1920 × 1200 da área útil de 1908 × 1032. O encaixe preserva as proporções. Sessões antigas mantêm o padrão até uma escolha explícita.

Quando a normalização de preenchimentos falha, a prévia mantém a imagem sem as edições desse passe e indica o aviso. A exportação usa essa mesma imagem. Verifique cada área em escala suficiente. Uma leitura branca pode deixar fragmentos na placa escura. Compare também os ícones da estação, os rótulos das linhas e os cabeçalhos antes de liberar o lote.

**Avisos técnicos** explicam situações sem uma decisão direta sobre a imagem. Um problema de origem ausente, OCR incompleto ou recorte sem confirmação exige corrigir a causa e concluir a preparação. Se a tela indicar uma falha de preparação, use **Tentar novamente** após a correção.

Um aviso de cor residual, preenchimento ou limite de amostragem permite incluir a tela no ZIP quando não há bloqueio. Uma leitura pendente preservada também pode seguir para o pacote. Confira os casos inconclusivos no PNG e na original. A revisão de engenharia continua necessária antes do uso operacional.

Ao concluir a preparação, escolha **Validar e continuar**. Se restarem apenas avisos, use **Revisar avisos** para consultá-los ou **Continuar com avisos** para seguir ao resumo. Quando o lote já estiver validado, use **Continuar para exportação**.

## Conferir o ZIP

Na etapa **Exportar**, confira o resumo e escolha **Exportar ZIP**. Você pode editar o nome sugerido na janela de salvamento. Use um nome livre para conservar um pacote anterior. Confira o relatório e abra o ZIP recém-gravado.

Se aparecer **Exportação parcial**, confira quais telas faltaram. Em caso de falha, veja a mensagem da última tentativa. **Resultado anterior** se refere a uma operação anterior e pode apontar para outro arquivo. Um bloqueio por dano à imagem impede gravar o ZIP final.

O PNG é a referência de pixels. O JPG de qualidade 100 usa compressão com perdas. Para omiti-lo, marque **Omitir a cópia JPG com perdas** em **Ajustes do lote** antes de validar. A planilha **Tags.xlsx** mantém as 14 colunas de **Tags**. A coluna do arquivo JPG fica vazia quando a cópia foi omitida. A aba **Ocorrências** vincula a linha da primeira aba ao PNG e aos identificadores da tag, da leitura e da unidade. A sexta coluna contém PV ou SP quando informado. Uma tag ligada a duas leituras gera duas linhas. Confirme as associações e o papel de cada valor no documento de engenharia.

Uma sessão salva na etapa **Exportar** com a revisão vigente pode ser exportada pelo terminal, inclusive com avisos.

```powershell
.\HMI_Migration_Tool.exe --session .\revisao.pivision --export .\resultado.zip
```

Use o mesmo ambiente e um nome de destino livre. A CLI verifica a sessão, a identidade da revisão e a qualidade da saída. Quando o ZIP é gravado, o relatório em JSON conta as telas com avisos em `qa_warning_screens` e informa os motivos por tela em `warnings`. O campo `failed` conta apenas telas que não foram exportadas. O comando `--inspect` continua retornando erro e gravando o diagnóstico quando a inspeção reprova. O identificador de revisão detecta mudanças e não autentica o revisor. Em caso de divergência, reabra na interface, valide e salve novamente. Preserve o original antes de migrar uma sessão.

A validação automatizada não comprova continuidade de todas as linhas nem a classificação de todo estado operacional. Revise as telas no ambiente de destino antes da implantação.

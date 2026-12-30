# HMI Migration Tool — Guia de uso

Na versão 4.1.12, compare a imagem normalizada com a original antes de exportar. Confira as unidades, os contornos, as placas e os comandos das bombas. A planilha Tags.xlsx guarda as leituras originais vinculadas às tags.

Consulte os [critérios de normalização](QA_4.1.12.md), a [cobertura do OCR](COBERTURA_OCR.md) e as instruções de [revisão e exportação](REVISAO_E_EXPORTACAO.md).

## Comece aqui

O HMI Migration Tool prepara fundos de sinóticos para a montagem de objetos no PI Vision. Siga as quatro etapas na ordem **Selecionar telas → Delimitar → Revisar → Exportar**.

A limpeza padrão é automática, preservando geometria, identificadores estáticos, contornos e unidades. O perfil de saída padrão é 3072 × 1806 px, com proporções preservadas. Cada tela recebe um PNG sem perdas. O ZIP também inclui Tags.xlsx e, por padrão, uma cópia JPG de qualidade 100.

### Seu primeiro pacote

1. Use Adicionar arquivos e marque somente as telas que pretende migrar.
2. Avance para Delimitar, confira o recorte de cada tela e inclua o título do sinótico.
3. Clique em Confirmar recortes. A preparação começa automaticamente; acompanhe o OCR e as comparações prontas.
4. Em Revisar, confira Original e Normalizada nos dois painéis. Use Mostrar revisão quando precisar conferir ou corrigir uma pendência.
5. Se aparecer Revisar bloqueio, corrija a retirada indicada e aguarde a nova verificação. Quando a validação permitir avançar, confira o resumo em Exportar, clique em Exportar ZIP e escolha o destino.

Os arquivos de origem são preservados. Salve uma sessão antes de encerrar ou iniciar outro trabalho para retomar recortes e correções de análise.

## Instalar e preparar

Use o instalador MSI/EXE ou a pasta completa do portátil. No portátil, execute HMI_Migration_Tool.exe sem separar o executável dos arquivos de apoio. Os componentes do OCR acompanham o pacote.

### ZIP baixado no Windows

Antes de extrair, abra as Propriedades do ZIP, marque Desbloquear quando essa opção aparecer e aplique. No PowerShell, a alternativa é o comando abaixo; substitua pacote.zip pelo nome baixado.

~~~powershell
Unblock-File -LiteralPath '.\pacote.zip'
~~~

Extraia o ZIP e execute Desbloquear.cmd na pasta extraída. O auxiliar desbloqueia os arquivos do pacote sem alterar políticas globais do Windows.

O instalador cria atalhos no Menu Iniciar e na Área de Trabalho do usuário. Veja a versão em Ajuda → Sobre. Ajuda → Abrir demonstração permite conhecer o fluxo com uma imagem de exemplo.

## 1. Selecionar telas

Use Adicionar arquivos, Arquivo → Adicionar arquivos ou arraste os arquivos para a janela. O seletor começa com todos os formatos aceitos: PDF, DOCX com mídia raster embutida, PNG, JPG/JPEG, BMP e TIF/TIFF.

Uma sessão recebe um documento PDF/DOCX ou um lote de imagens. Não misture documentos e imagens na mesma importação. TIFF com vários quadros deve ser separado em imagens de um quadro. Figuras vetoriais embutidas no Word não substituem a mídia raster suportada.

### Escolher o lote

- A fila começa sem telas marcadas. Marque as caixas das miniaturas desejadas e confira a contagem.
- A seleção em massa reúne todas, nenhuma e intervalo. Use as posições exibidas, começando em 1; por exemplo, 1-3, 5.
- Para localizar texto em PDF ou DOCX, digite no campo **Buscar no documento:** e pressione Enter. Percorra os resultados com **← Anterior** e **Próximo →**. O filtro de nome reduz a lista pelo nome do arquivo.
- Inspecione as miniaturas. Um duplo clique seleciona o cartão e abre o enquadramento; os controles de ampliação permitem examinar a origem.
- Para mudar o lote exportado, volte a esta etapa e altere a seleção.

Uma importação recusada mantém o projeto atual. Ao trocar de trabalho com alterações não salvas, escolha salvar, descartar ou cancelar conforme a mensagem.

## 2. Delimitar

Clique em **Sugerir recorte** para enquadrar a tela atual. Em PDFs, a sugestão usa a figura principal. Em imagens e documentos DOCX, o aplicativo procura a moldura do display. Confira se o sinótico e o título estão inteiros e se logotipos do documento, carimbos e margens ficaram de fora. Ajuste as bordas se precisar. Ctrl+Z desfaz o último ajuste.

Com uma única página de PDF selecionada, **Detectar moldura** oferece outra opção de enquadramento. Com várias telas selecionadas, **Detectar molduras do lote** procura a moldura de cada uma. Essa ação pode substituir os recortes anteriores. Confira cada tela antes de confirmar.

### Corrigir o enquadramento

- Arraste as alças dos cantos ou das bordas da imagem. Use a lupa para conferir o limite.
- Usar página inteira restaura o enquadramento quando a origem já está pronta ou você precisa recomeçar.
- Copiar recorte para selecionadas aplica a mesma posição proporcional. Confira páginas com tamanhos ou disposições diferentes.
- Precisão e inclinação oferece X, Y, largura e altura em px ou %. Corrija a inclinação manual somente quando necessário.
- A limpeza da interface da estação retira barras e bordas comprovadas, preservando o título. Confira o enquadramento na comparação.

O recorte é livre. O app preserva a proporção ao encaixar o conteúdo na resolução escolhida.

Clique em Confirmar recortes depois de conferir as selecionadas. A ação valida os recortes, abre a revisão e inicia automaticamente a preparação do lote.

## Preparação automática

A tela em foco recebe prioridade. Revise cada comparação pronta enquanto o restante continua em segundo plano. O progresso informa quantas telas estão prontas e a fase real.

- Reconhecendo texto (OCR): o app está analisando a escrita da origem.
- Reutilizando OCR: há um reconhecimento compatível disponível.
- Preparando comparação: a imagem normalizada e suas proteções estão sendo calculadas.

Durante o OCR ativo, o indicador vermelho pulsa e a barra acompanha o trabalho concluído e a fase real. Voltar e avançar com os mesmos recortes reaproveita análises válidas. Corrigir uma região atualiza a prévia; mudar origem ou recorte pode exigir nova análise da tela afetada.

**Cancelar** preserva os resultados concluídos. O aplicativo pode precisar concluir a operação em andamento antes de parar. Para continuar, clique em **Retomar preparação** na barra inferior, mesmo com o painel de revisão recolhido. Durante a preparação, use **Validar após a preparação** para iniciar a validação assim que o lote estiver pronto.

Se a preparação falhar, leia a mensagem, corrija a causa e clique em **Tentar novamente** na tela afetada. **Confirmar recortes** inicia o OCR automaticamente quando necessário.

## 3. Revisar

Ao entrar em Revisar, a lateral fica recolhida e o modo Dois painéis mostra Original e Normalizada lado a lado. Isso também vale ao voltar à etapa ou retomar uma sessão. Use Mostrar revisão para abrir a lateral e Recolher revisão para ampliar as imagens.

Compare cada tela selecionada com a original. A limpeza retira leituras numéricas confirmadas e as indicações dinâmicas M, M*, SBY e DTY. As caixas **MOS, ASUO e MSUO** conservam a sigla e a moldura completa, inclusive a borda superior. A limpeza retira o realce de ativação e a contagem regressiva. Confira essas caixas também ao abrir uma sessão antiga.

Em tabelas identificadas de limites de nível, os números são retirados, mantendo siglas, sinais de igualdade, unidades e grade. Nos painéis TRIP MULTIPLIER e STANDBY SELECTOR identificados, a limpeza esvazia os campos variáveis e mantém títulos, legendas e molduras. Referências de equipamentos reconhecidas nesses campos continuam no inventário de tags.

Confira se as letras de comando das bombas ocupam as mesmas posições da origem. Compare também o título e a indicação de módulo depois da retirada dos controles da estação.

O aplicativo só separa uma leitura da unidade quando consegue localizar os dígitos na origem. Tags, identificadores estáticos e áreas Proteger têm prioridade. Se o número e a unidade ocuparem a mesma caixa, confira o resultado antes de pedir a retirada.

### Como percorrer a revisão

O cabeçalho identifica a tela em foco. Você pode conferir uma comparação pronta enquanto as outras telas são preparadas. O progresso e os avisos das demais telas dizem respeito ao lote. Mesmo sem avisos automáticos, confira a imagem.

- Pendências desta tela mostra quantas decisões e quantos avisos técnicos há na tela atual. Se houver vários motivos para conferir a mesma região, eles aparecem juntos.
- Selecione uma decisão para localizar a ocorrência na imagem original. Com mais de uma decisão, Anterior e Próxima aparecem nas direções disponíveis. Use Alt+↑ ou Alt+↓ com a fila ou o campo Texto reconhecido em foco. Se houver uma edição em andamento, confirme o que fazer com ela antes de mudar de ocorrência. Para mudar de sinótico, use as setas ao lado do número da tela.
- Avisos técnicos descrevem problemas sem uma decisão de imagem disponível. Leia a orientação. Se a preparação falhar, corrija a causa indicada e use Tentar novamente.
- Ver elementos detectados abre a lista de regiões do recorte, inclusive as já tratadas. Voltar às pendências retorna às decisões dessa tela.
- Ver tags abre uma consulta temporária. Use Voltar à revisão para retornar. Diagnóstico, O que é preservado? e Regras da estação ficam em Ajuda.

A validação abrange todas as telas selecionadas. As proteções automáticas e as de sessões antigas continuam válidas.

O fundo reserva espaço para os dados que a equipe vai inserir no PI Vision. Um campo vazio não indica que o equipamento esteja desligado, o tanque vazio ou o alarme inativo. A limpeza clareia os preenchimentos dinâmicos reconhecidos e conserva textos fixos, contornos, graduações e unidades.

## Comparar e editar regiões

Dois painéis mostra origem e normalizada lado a lado. Comparação alinha as camadas e permite arrastar a divisória na imagem. Sincronizar zoom é o padrão; percentuais podem diferir pelas dimensões distintas da página original e do canvas final. Use + e −, 100%, Ajustar e ampliar. Ctrl+roda aproxima no cursor; Space+arrastar ou botão do meio move. Na comparação, arraste o fundo para navegar e a divisória para revelar antes/depois.

Localize a região na lista de revisão. O destaque piscante na imagem original serve para conferência e não entra no ZIP. A imagem permite ampliar e comparar, sem desenhar novas regiões ou proteções.

### Decidir o que fica na imagem

1. Abra Mostrar revisão e selecione a ocorrência. Confira a área destacada na original e a mesma área na normalizada.
2. Em Corrigir análise, confira o texto reconhecido e o resultado previsto. Se o tipo estiver incorreto, abra Corrigir classificação. Para separar uma leitura recém-classificada como Valor, confirme a classificação primeiro.
3. Quando o conteúdo permitir, escolha Manter na imagem para preservar o elemento ou Remover da imagem para retirar a leitura ou o estado dinâmico identificado. Para uma leitura com unidade, confira a separação antes de remover.
4. Se o QA localizar um componente colorido, confira sua função. Use Manter na imagem para um símbolo fixo ou Remover da imagem para o resíduo indicado. A ação se limita ao componente identificado.
5. Aguarde a atualização da prévia e do QA. Confira a unidade, a moldura e os símbolos vizinhos. O item tratado aparece na lista com a decisão aplicada. Ctrl+Z desfaz a alteração.

Para uma leitura com texto vazio e sem confirmação numérica, use Reconhecer texto nesta região quando disponível. Confira o resultado no rascunho antes de confirmar.

As alterações ficam em rascunho até a confirmação. Descartar edição cancela o rascunho e Voltar à lista retorna à fila. Rascunhos não entram na sessão, no inventário ou no ZIP. Com uma edição em aberto, Desfazer e Refazer oferecem duas opções. Continue editando para conservar o rascunho ou descarte a edição para percorrer o histórico de alterações confirmadas.

Ao abrir um elemento já tratado, confira se ele foi removido ou preservado. Se a decisão estiver correta, volte à lista. Só use a ação inversa se desejar mudar o resultado.

### Quando aparecer Revisar bloqueio

Um pedido ativo para apagar uma leitura sem confirmação dos dígitos ou sem separá-los da unidade impede a exportação. Use Revisar bloqueio para abrir a ocorrência indicada.

- Para conservar o campo completo, escolha Manter na imagem. Em um campo com 12,5 bar, o número e a unidade ficam juntos.
- Para retirar apenas 12,5, use Separar valor e unidade. Confira se a prévia identifica 12,5 como número e bar como unidade. Só então escolha Remover da imagem, se disponível.
- Se o aplicativo não conseguir delimitar o número, confira o texto e o tipo na origem. Preserve o campo inteiro se a separação continuar incerta. Não apague a unidade do texto reconhecido para forçar a retirada.

Aguarde a nova verificação. Se Revisar bloqueio continuar visível, abra a ocorrência indicada e confira o motivo. A exportação depende da validação do lote inteiro.

### Conferir os vínculos do inventário

Em Vínculos do inventário · opcional, confira a tag, a unidade e a função de cada leitura. Pesquise por texto ou por # seguido do identificador. Informe PV ou SP apenas quando a documentação distinguir a variável de processo do valor de referência. Em caso de dúvida, deixe o vínculo opcional em branco. Aplicar vínculo atualiza o inventário e mantém a decisão sobre a imagem.

Se uma leitura desaparecer após novo reconhecimento, confira o vínculo indicado. Use Descartar vínculo sem leitura somente se a associação tiver perdido a validade. O comando descarta apenas esse vínculo e preserva as regiões e os demais vínculos. Ctrl+Z desfaz.

## Tratamento automático da imagem

A prévia, o PNG e o JPG usam somente branco, preto e tons de cinza, inclusive em sessões antigas com fundos coloridos. A imagem original permanece disponível para comparação. As placas MOS, ASUO, MSUO, UCP e LCP mantêm letras escuras em fundo cinza claro. O QA avalia as cores finais e confere resíduos e contornos com base na origem.

Quando A e R ficam acima de O, as letras aparecem diretamente sobre o fundo, sem quadrados ou preenchimento escuro. No grupo com U e R acima de O, confira se a posição vazia continua livre. As placas PSD, ESD e HIPPS conservam o identificador em preto sobre cinza claro. Nas placas PSD, verifique os quatro lados da moldura e a ligação com a válvula.

O programa retira **L, LL, H e HH** quando a posição junto ao visor, a tag, a leitura, a moldura e o símbolo de prioridade confirmam uma indicação de alarme ativo. As mesmas letras permanecem em limites fixos, legendas e unidades. Em caso de dúvida, compare o indicador completo com a captura.

Em SET @, o programa retira o valor numérico confirmado e conserva SET @ e a unidade, inclusive junto a tags de válvulas.

O programa limpa estados reconhecidos em campos próprios, como NORMAL, ACTVTD, ALARM, STOP, DISABLE e N_AVAILABLE. Em uma faixa SEQ STATUS com a identificação do equipamento seguida de TRIPPED, a limpeza retira apenas TRIPPED. A legenda, a identificação e a moldura permanecem. A limpeza também retira indicadores de exclamação e o seletor CTRL entre estações quando reconhecido fora do cabeçalho.

A preparação não exige escolher modos, alarmes ou unidades. Preenchimentos escuros só passam a claros quando o formato e o contexto comprovam o componente; a proximidade de uma tag não autoriza apagar outro símbolo. Contornos, textos, tubulações, unidades e áreas Proteger continuam preservados.

O modelo v12 auxilia automaticamente o clareamento de preenchimentos neutros. Ele já está no executável; não há arquivo de modelo a instalar ou configuração a escolher. O OCR continua responsável por reconhecer tags, valores e unidades. Resultados compatíveis são reaproveitados ao revisar e exportar. Se a preparação falhar, use Tentar novamente na tela indicada; a exportação aguarda uma preparação válida.

Sessões antigas revalidam a análise na versão vigente do pipeline. Preferências ou escolhas conflitantes com a política automática são migradas; uma opção antiga de retirada de unidades não permite apagá-las.

### Ajustes do lote e regras da estação

Em Ajustes do lote, escolha a resolução de saída. Para mudar o fundo, marque Personalizar tom do fundo e ajuste Tom de cinza. Confira textos e contornos na prévia da tela atual. Aplicar ao lote (N) estende a mudança às N telas selecionadas. Descartar prévia restaura os ajustes confirmados.

Restaurar aparência repõe os ajustes visuais padrão no rascunho e preserva recortes, OCR, correções manuais e regras da estação. Confira a aparência ao retomar uma sessão com ajustes antigos.

Em Ajuda → Regras da estação, use uma regra por linha: texto exato ou prefixo com asterisco final. O curinga isolado, mais de 64 regras ou mais de 4.096 caracteres são rejeitados integralmente. Verificar candidatos no lote executa as mesmas condições de identificação do processamento e permite inspecionar cada candidato. Clique em um resultado para destacá-lo na imagem original sem fechar o rascunho de regras. Confira um identificador mal classificado como rótulo antes de confirmar; tags, proteções e marcações manuais preservadas são excluídas pelo motor. As regras pertencem ao projeto. Restaurar regras da estação é uma operação separada de Restaurar aparência.

Passe o cursor sobre botões, ícones e campos para obter ajuda contextual. Controles desabilitados também explicam sua função e os pré-requisitos. F1 abre o guia com índice e busca.

Prefira uma origem nítida: ampliar ou tratar a imagem não recupera detalhes ausentes no documento.

## 4. Exportar e conferir o pacote

Quando a preparação terminar, use Validar e continuar. Se aparecer Revisar bloqueio, confira a ocorrência na etapa Revisar. Com apenas avisos, use Revisar avisos para consultá-los ou Continuar com avisos para seguir ao resumo. Continuar para exportação aparece quando o lote já foi validado.

O QA verifica dimensões, proteções, contornos e resíduos. Um aviso de QA ou uma análise pendente com o elemento preservado permite incluir a tela no ZIP se não houver bloqueio. O relatório mantém os avisos. Confira a imagem antes do uso operacional.

Se o QA confirmar perda total ou parcial de uma unidade, dano a um contorno estático ou alteração de pixels protegidos, a exportação do lote inteiro fica bloqueada. Compare a área indicada com a original, corrija o recorte ou a remoção que causou o dano e valide o lote novamente.

Na etapa Exportar, confira o resumo e clique em Exportar ZIP. Confira a pasta e edite o nome sugerido, se necessário. Escolha um nome livre para preservar um pacote anterior. Se a origem ou o recorte mudou, conclua a preparação e a validação solicitadas antes de exportar.

### Conteúdo do ZIP

- A pasta displays/ contém um PNG sem perdas por tela exportada e, por padrão, uma cópia JPG de qualidade 100.
- Tags.xlsx: tags, valores originais, unidades, coordenadas e nomes dos arquivos correspondentes.
- Por padrão, as imagens usam 3072 × 1806 px, com proporções preservadas e margens quando necessárias. Para incluir apenas PNG e planilha, marque **Omitir a cópia JPG com perdas** em Ajustes do lote.

O PNG preserva os pixels da prévia normalizada. O JPG usa compressão com perdas mesmo em qualidade 100. Prefira o PNG para preservar o texto e os traços.

Antes de salvar, o aplicativo abre o ZIP temporário e confere as imagens, as abas de Tags.xlsx e os vínculos entre a planilha e as imagens. Se essa conferência falhar, leia a mensagem e corrija a causa antes de tentar novamente. Essa verificação do pacote é independente dos avisos de revisão.

Confira quantidade e caminho no relatório. Em Exportação parcial, examine as falhas: o ZIP não representa todas as selecionadas. Corrija e exporte novamente para outro nome. Abrir pasta de destino mostra onde foi salvo.

Depois de mudar a revisão, o resultado anterior fica identificado como histórico. Exporte novamente para obter um pacote com a análise atual.

## Tags e inventário

Tags.xlsx acompanha obrigatoriamente o ZIP. A aba Tags traz as ocorrências elegíveis pela geometria final, inclusive tags literais sem normalização, tela, valor original e unidade associados, posição e tamanho normalizados e em pixels, e nomes de PNG/JPG. As leituras originais são conservadas na planilha mesmo quando retiradas da imagem. Coordenadas normalizadas usam 0 a 1 e se referem ao canvas final.

Os cabeçalhos de **Tags.xlsx** e o nome da aba **Ocorrências** seguem uma convenção fixa em português, independentemente do idioma da interface. Isso mantém a compatibilidade com os scripts existentes. Ao integrar a planilha a outro sistema, preserve os nomes das abas **Tags** e **Ocorrências** e os cabeçalhos originais.

Uma tag pode ter várias ocorrências. Valor ou unidade podem ficar vazios se faltar uma associação única e confirmada. Para revisar a associação, abra Vínculos do inventário · opcional na leitura correspondente.

Para editar regiões em planilha ou integrar outro fluxo, use Arquivo → Inventário → Exportar inventário… em CSV UTF-8, XLSX ou JSON. Esse inventário de edição é diferente de Tags.xlsx.

Reimporte por Importar inventário… na mesma revisão. Use o inventário para corrigir análises e coordenadas finais, normalizadas ou em pixels; se alterar as duas representações, elas precisam concordar. Unidades e identificadores estáticos não podem ser reclassificados para retirada. Campos de decisão obedecem à política automática. Preserve identidades, revisão, assinatura da origem, campos source_* e o campo geometry. Não reaproveite linhas de regiões excluídas. Inventários antigos incompatíveis devem ser reexportados. Uma importação rejeitada não aplica parte das alterações.

Os campos unit, value e policy_action são derivados e servem somente para consulta: editá-los não muda a revisão. Corrija associações em Vínculos do inventário · opcional. No CSV, preserve text_encoding; essa marca permite recuperar com segurança o texto escapado contra fórmulas. O XLSX conserva esses campos como texto.

## Sessões e recuperação

Arquivo → Salvar sessão, ou Ctrl+S, grava .pivision com seleção, recortes, regiões, associações e correções. O ponto ao lado de Salvar sessão indica alterações não salvas. Arquivo → Abrir sessão retoma o trabalho; Ctrl+O abre origens.

A sessão referencia as origens, sem incorporá-las. Mantenha os arquivos disponíveis nos caminhos usados. A retomada revalida o necessário; uma origem modificada pode exigir nova preparação e conferência.

Arquivo → Nova sessão inicia outro trabalho após a confirmação de descarte quando necessária. Desfazer e Refazer corrigem alterações. Salvar a sessão não gera o ZIP; exportar não substitui salvar a sessão.

## Preferências e armazenamento local

Em Preferências → Idioma, clique em Português (Brasil) ou English (US). Os menus e a ajuda mudam na mesma sessão. O aplicativo salva a escolha para a próxima abertura. O texto dos documentos, as tags e as unidades permanecem no idioma de origem.

Em Preferências, escolha também o tema e configure o armazenamento local. As ações que aguardam sua decisão recebem um contorno pulsante. A indicação do OCR e a ocorrência selecionada também pulsam. Para ver uma explicação, passe o mouse sobre o controle ou use Tab para focar a interrogação. Você também pode clicar nela. Esc fecha a ajuda antes de sair da edição.

Em Preferências → Armazenamento local, Desativar cache em disco (somente RAM) mantém temporários de OCR e miniaturas na memória. Ao encerrar, esses temporários são perdidos. Limpar cache de OCR apaga o reconhecimento armazenado em RAM e no disco; uma próxima análise pode precisar refazê-lo. Essa ação não apaga origens, sessões ou ZIPs e não desfaz a revisão salva.

### Privacidade dos documentos

O processamento das imagens e o reconhecimento de texto ocorrem localmente. Sessões e pacotes são gravados nos destinos escolhidos pelo operador. Os controles de armazenamento administram temporários; não são opções de compartilhamento de documentos.

## Resolver problemas

### Arquivo recusado ou origem não encontrada

Confira formato e regra de um documento ou lote de imagens. Separe TIFF multipágina e use mídia raster para figuras vetoriais do Word. Se a origem de uma sessão estiver ausente, restaure o caminho salvo ou inicie outro trabalho com a origem disponível; a sessão não contém o documento.

### OCR demorado, interrompido ou com falha

Marque somente as telas necessárias e acompanhe a tela em foco. Leia o progresso antes de pedir outra análise. Cancelar mantém o concluído; Retomar preparação ou Tentar novamente recupera o pendente. Se faltar um componente, extraia novamente o pacote completo e confira a mensagem.

### Sobrou valor, cor, triângulo ou houve corte

Compare em 100% com a origem. Confira caixa, tipo, confirmação e associações. Corrija ou reexecute o OCR local da leitura. Para conteúdo estático, confira sua classificação na análise existente; as proteções existentes continuam válidas. Desfaça uma correção incorreta e confira a nova prévia.

### Exportação bloqueada, Excel vazio ou resultado antigo

Use Revisar bloqueio se houver uma retirada numérica sem confirmação. Se a preparação falhou, confira a origem e o recorte. Para falhas ao salvar, verifique a pasta e o nome escolhido. Se faltarem tags, consulte Ver tags, confira a classificação e os vínculos e abra Tags.xlsx no ZIP mais recente.

### O app não inicia no Windows

Confira o desbloqueio e os arquivos de apoio ao lado do executável. Se usar instalador, confira o atalho e a versão em Ajuda → Sobre. Para suporte, informe versão, etapa, erro e se o problema ocorre na demonstração; compartilhe a origem pelo canal interno apropriado.

## Atalhos e mouse

Os atalhos seguem o foco e a disponibilidade da operação. Enquanto digita, confira o foco antes de agir sobre regiões.

- Ctrl+O: adicionar origens.
- Ctrl+S: salvar sessão.
- Ctrl+Z: desfazer; Ctrl+Y ou Ctrl+Shift+Z: refazer.
- Ctrl+Enter: ação principal da etapa atual.
- F1: abrir ou fechar o guia. Esc ou Fechar: sair da ajuda.
- Ctrl+F na ajuda: focar a busca do guia.
- Ctrl+0 nas imagens: ajustar à área disponível.
- Ctrl+roda: ampliar ou reduzir no cursor.
- Space+arrastar ou botão do meio: mover a imagem.
- Alt+← / Alt+→ ou PgUp / PgDn: percorrer selecionadas em Delimitar/Revisar.
- Alt+↑ / Alt+↓ com a fila ou o campo Texto reconhecido em foco percorrem as decisões da tela atual.
- Enter na fila: abrir a ocorrência. Tab: percorrer campos sem aplicar.
- Esc: cancelar o arrasto ou sair do modo; ao fechar uma edição alterada, decidir sobre o rascunho.

## Revisão e exportação

Em uma página de PDF com várias figuras, clique em **Sugerir recorte** para conferir o enquadramento da imagem principal. Verifique as notas e outras telas fora dos limites sugeridos. Ctrl+Z restaura o recorte anterior.

Em **Ajustes do lote**, escolha o tamanho de saída. A área útil de 1908 × 1032 e o monitor de 1920 × 1200 são opções distintas. Projetos antigos mantêm 3072 × 1806 até você escolher outro tamanho. Valide o lote novamente depois de mudar a resolução ou a origem.

### Conferência opcional da cobertura do OCR

Para comparar uma página com uma lista independente de ocorrências esperadas, prepare um arquivo no [formato de referência](COBERTURA_OCR.md). Na pasta do aplicativo, execute o comando abaixo no PowerShell com uma nova pasta de saída.

~~~powershell
.\HMI_Migration_Tool.exe --inspect conferencia --page 1 --ocr-reference referencia.json entrada.pdf
~~~

Confira `quality.json`. O campo `normalization_verified` exige uma referência completa, uma correspondência única para cada ocorrência obrigatória, nenhuma remoção inesperada, aprovação na inspeção e uma lista `ocr_coverage.material_unverified` vazia. Essa lista identifica ocorrências sem confirmação visual suficiente. Uma amostra ou a ausência de referência impede a confirmação de cobertura integral.

### Exportar uma sessão validada

Salve a sessão na etapa **Exportar**. Escolha um nome de ZIP livre e execute o comando no mesmo ambiente.

~~~powershell
.\HMI_Migration_Tool.exe --session revisao.pivision --export aprovado.zip
~~~

Consulte os avisos de QA em `warnings` e o total de telas afetadas em `qa_warning_screens`. Confira as regiões indicadas antes do uso operacional. Em **Tags.xlsx**, cada linha de **Ocorrências** identifica a linha da aba **Tags**, o arquivo PNG, os identificadores da tag, da leitura e da unidade e a função opcional PV ou SP.

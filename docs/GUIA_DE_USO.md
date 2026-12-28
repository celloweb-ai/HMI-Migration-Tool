# HMI Migration Tool — Guia de uso

Na versão 4.1.9, compare a imagem normalizada com a original antes de exportar. Confira as unidades, os contornos, as placas e os comandos das bombas. A planilha Tags.xlsx guarda as leituras originais vinculadas às tags.

Consulte os [critérios de normalização](QA_PIPELINE_33.md), a [cobertura do OCR](COBERTURA_OCR.md) e as instruções de [revisão e exportação](REVISAO_E_EXPORTACAO.md).

## Comece aqui

O HMI Migration Tool prepara fundos de sinóticos para a montagem de objetos no PI Vision. O fluxo tem quatro etapas: Selecionar telas → Delimitar display → Revisar → Exportar.

A limpeza padrão é automática, preservando geometria, identificadores estáticos, contornos e unidades. O perfil de saída padrão é 3072 × 1806 px, com proporções preservadas. Cada tela recebe um PNG sem perdas. O ZIP também inclui Tags.xlsx e, por padrão, uma cópia JPG de qualidade 100.

### Seu primeiro pacote

1. Use Adicionar arquivos e marque somente as telas que pretende migrar.
2. Avance para Delimitar, confira o recorte de cada tela e inclua o título do sinótico.
3. Clique em Confirmar recortes. A preparação começa automaticamente; acompanhe o OCR e as comparações prontas.
4. Em Revisar, confira Original e Normalizada nos dois painéis. Use Mostrar revisão quando precisar conferir ou corrigir uma pendência.
5. Clique em Validar e continuar ou em Continuar com avisos. Na etapa Exportar, confira o resumo, clique em Exportar ZIP e escolha o destino.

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
- O filtro de nome reduz a lista. Buscar no documento procura conteúdo em PDF/DOCX; Anterior e Próximo percorrem resultados.
- Inspecione as miniaturas. Um duplo clique seleciona o cartão e abre o enquadramento; os controles de ampliação permitem examinar a origem.
- Para mudar o lote exportado, volte a esta etapa e altere a seleção.

Uma importação recusada mantém o projeto atual. Ao trocar de trabalho com alterações não salvas, escolha salvar, descartar ou cancelar conforme a mensagem.

## 2. Delimitar display

O recorte deve conter o sinótico e seu título, deixando de fora logotipos do documento, carimbos e margens. Detectar molduras do lote propõe o enquadramento das selecionadas; confira cada proposta.

### Corrigir o enquadramento

- Use Recortar display e arraste as alças dos cantos ou bordas. A lupa ajuda a conferir o limite.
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

Cancelar preserva o concluído. Use Retomar preparação ou Tentar novamente quando aparecerem. O cancelamento ocorre entre chamadas de processamento; uma chamada em execução pode precisar terminar.

Se uma tela falhar, leia o erro antes de repetir. Reanalisar recupera uma análise ausente, desatualizada ou com falha; não é necessário iniciar OCR manualmente após Confirmar recortes.

## 3. Revisar

Ao entrar nesta etapa, a revisão fica recolhida e Original e Normalizada aparecem em Dois painéis. Isso também vale ao voltar à etapa ou retomar uma sessão na revisão. Use Mostrar revisão para abrir a lateral. Se houver uma pendência, esse comando recebe destaque pulsante; abrir um item mostra seus detalhes e o destaque na imagem original.

Compare cada tela selecionada com a original. A limpeza retira leituras numéricas confirmadas e as indicações dinâmicas M, M*, SBY e DTY. As caixas **MOS, ASUO e MSUO** conservam a sigla e a moldura completa, inclusive a borda superior. A limpeza retira o realce de ativação e a contagem regressiva. Confira essas caixas também ao abrir uma sessão antiga.

Em tabelas identificadas de limites de nível, os números são retirados, mantendo siglas, sinais de igualdade, unidades e grade. Nos painéis TRIP MULTIPLIER e STANDBY SELECTOR identificados, a limpeza esvazia os campos variáveis e mantém títulos, legendas e molduras. Referências de equipamentos reconhecidas nesses campos continuam no inventário de tags.

Confira se as letras de comando das bombas ocupam as mesmas posições da origem. Compare também o título e a indicação de módulo depois da retirada dos controles da estação.

Campos compostos são separados por geometria numérica comprovada ou pela tinta da origem. Se não houver separação segura, a retirada fica bloqueada para corrigir a análise. Tags, identificadores estáticos e áreas Proteger conservam prioridade.

### Cabeçalho, fila e editor

O cabeçalho identifica a tela atual, sua preparação, a qualidade vigente e o progresso do lote. Uma tela pronta pode ser revisada enquanto outras continuam em preparação. Os avisos das outras telas aparecem separadamente. A análise restante pode revelar novos problemas. Sem avisos automáticos não certifica cobertura integral do OCR nem substitui a conferência visual. Qualidade desatualizada não equivale a aprovação.

- Pendências desta tela reúne problemas de origem, preparação, reconhecimento e qualidade. A orientação vem antes dos itens e indica o que conferir. Sem pendências, a navegação desaparece: confira a imagem normalizada e continue. Ver elementos detectados é uma consulta secundária; Voltar às pendências retoma a revisão das exceções.
- O escopo é sempre Esta tela. Anterior e Próxima, com o contador da ocorrência, aparecem somente quando há mais de uma pendência. Alt+↑/↓ funciona com a fila focada. Use as setas de telas para outro sinótico. A validação do lote continua verificando todas as selecionadas.
- Clique na fila para abrir a ocorrência. Ela pisca na imagem original, com enquadramento automático. Problemas de pixels sem caixa OCR também são localizados quando há prova. Uma causa global sem localização abre a comparação da tela; nenhum destaque arbitrário é criado.
- Uma associação opcional incerta pode ficar em branco. Ela não bloqueia, por si só, a exportação nem autoriza apagar pixels.
- Ver tags abre uma consulta temporária. Voltar à revisão preserva o contexto. Diagnóstico, O que é preservado? e Regras da estação ficam em Ajuda.

Corrija na fila somente as exceções apontadas pela análise. As proteções automáticas e as de sessões antigas continuam válidas.

O fundo reserva espaço para os dados que a equipe vai inserir no PI Vision. Um campo vazio não indica que o equipamento esteja desligado, o tanque vazio ou o alarme inativo. A limpeza clareia os preenchimentos dinâmicos reconhecidos e conserva textos fixos, contornos, graduações e unidades.

## Comparar e editar regiões

Dois painéis mostra origem e normalizada lado a lado. Comparação alinha as camadas e permite arrastar a divisória na imagem. Sincronizar zoom é o padrão; percentuais podem diferir pelas dimensões distintas da página original e do canvas final. Use + e −, 100%, Ajustar e ampliar. Ctrl+roda aproxima no cursor; Space+arrastar ou botão do meio move. Na comparação, arraste o fundo para navegar e a divisória para revelar antes/depois.

A revisão não oferece seleção pela imagem, desenho, criação de regiões ou nova proteção manual. Use o Navegador de Pendências para localizar e corrigir análises existentes. O destaque piscante é apenas visual e nunca entra nos pixels normalizados ou no ZIP. Ao terminar o OCR, os dois painéis são exibidos automaticamente; o modo Comparação continua disponível.

### Corrigir um item

1. Use Mostrar revisão, abra a ocorrência na fila ou navegue com Anterior e Próxima. A região pisca na original; não é necessário informar coordenadas.
2. Confira o texto, o tipo reconhecido e o tratamento previsto. **Corrigir classificação** expande as opções somente quando o tipo estiver errado. Corrija apenas quando o reconhecimento estiver errado.
3. Em um Valor composto, Separar valor e unidade mostra o número a retirar e a unidade a preservar. Sem prova segura, nada é apagado.
4. Reconhecer texto nesta região atende uma leitura existente com texto vazio e sem confirmação numérica. A resposta entra no rascunho e não substitui uma edição mais recente.
5. **Vínculos do inventário · opcional** permite conferir Tag, Unidade e função da leitura. A seção começa recolhida. Um vínculo opcional pode ficar vazio; mudar somente o vínculo não confirma a retirada de pixels.
6. Aceitar análise confirma conteúdo estático. Remover aplica a retirada prevista para leitura ou estado dinâmico. Remover resíduo neutraliza somente o componente colorido comprovado pela qualidade. Essas ações recalculam a prévia e o QA. Use Ver elementos detectados para consultar também os itens já tratados, que aparecem em outra cor. Desfazer reverte uma decisão.

As edições permanecem em rascunho até a confirmação. Descartar edição cancela o rascunho e Voltar à lista retorna à fila. Rascunhos não entram na sessão, inventário ou ZIP. Ao sair de uma edição alterada, o app permite confirmar, descartar ou continuar editando. Não existe exclusão de marcação como substituto para remover um resíduo da imagem.

## Tratamento automático da imagem

A prévia, o PNG e o JPG usam somente branco, preto e tons de cinza, inclusive em sessões antigas com fundos coloridos. A imagem original permanece disponível para comparação. As placas MOS, ASUO, MSUO, UCP e LCP mantêm letras escuras em fundo cinza claro. O QA avalia as cores finais e confere resíduos e contornos com base na origem.

Quando A e R ficam acima de O, as letras aparecem diretamente sobre o fundo, sem quadrados ou preenchimento escuro. No grupo com U e R acima de O, confira se a posição vazia continua livre. As placas PSD, ESD e HIPPS conservam o identificador em preto sobre cinza claro. Nas placas PSD, verifique os quatro lados da moldura e a ligação com a válvula.

O programa retira **L, LL, H e HH** quando a posição junto ao visor, a tag, a leitura, a moldura e o símbolo de prioridade confirmam uma indicação de alarme ativo. As mesmas letras permanecem em limites fixos, legendas e unidades. Em caso de dúvida, compare o indicador completo com a captura.

Em SET @, o programa preserva a legenda e a unidade e retira a leitura dinâmica confirmada. Uma pressão de abertura impressa junto à tag completa de uma PSV pode ser uma anotação de engenharia. O mesmo vale para um ajuste ao lado de BASE LINE vinculado a uma única PCV. Confira o contexto antes de corrigir a análise.

O programa limpa estados reconhecidos em campos próprios, como NORMAL, ACTVTD, ALARM, STOP, DISABLE e N_AVAILABLE. Em uma faixa SEQ STATUS com a identificação do equipamento seguida de TRIPPED, a limpeza retira apenas TRIPPED. A legenda, a identificação e a moldura permanecem. A limpeza também retira indicadores de exclamação e o seletor CTRL entre estações quando reconhecido fora do cabeçalho.

A preparação não exige escolher modos, alarmes ou unidades. Preenchimentos escuros só passam a claros quando o formato e o contexto comprovam o componente; a proximidade de uma tag não autoriza apagar outro símbolo. Contornos, textos, tubulações, unidades e áreas Proteger continuam preservados.

O modelo v12 auxilia automaticamente o clareamento de preenchimentos neutros. Ele já está no executável; não há arquivo de modelo a instalar ou configuração a escolher. O OCR continua responsável por reconhecer tags, valores e unidades. Resultados compatíveis são reaproveitados ao revisar e exportar. Se a preparação falhar, use Tentar novamente na tela indicada; a exportação aguarda uma preparação válida.

Sessões antigas revalidam a análise na versão vigente do pipeline. Preferências ou escolhas conflitantes com a política automática são migradas; uma opção antiga de retirada de unidades não permite apagá-las.

### Ajustes do lote e regras da estação

Em Ajustes do lote, Tratar imagem degradada usa intensidade conservadora de 15%. O tom de cinza do fundo pode ser personalizado. Experimente na tela em foco: mover o controle de tom não reaplica o lote. Aplicar ao lote (N) informa o alcance, confirma uma revisão e uma operação de desfazer. Descartar prévia recompõe fundo, contraste e ajustes confirmados.

Restaurar aparência afeta os filtros e o fundo do rascunho, mantendo recortes, OCR, correções e regras da estação. Confirme o resultado para aplicar. Ajustes antigos que ainda influenciam a imagem são identificados; confira a aparência ao retomar uma sessão legada.

Em Ajuda → Regras da estação, use uma regra por linha: texto exato ou prefixo com asterisco final. O curinga isolado, mais de 64 regras ou mais de 4.096 caracteres são rejeitados integralmente. Verificar candidatos no lote executa as mesmas condições de identificação do processamento e permite inspecionar cada candidato. Confira um identificador mal classificado como rótulo antes de confirmar; tags, proteções e marcações manuais preservadas são excluídas pelo motor. As regras pertencem ao projeto. Restaurar regras da estação é uma operação separada de Restaurar aparência.

Passe o cursor sobre botões, ícones e campos para obter ajuda contextual. Controles desabilitados também explicam sua função e os pré-requisitos. F1 abre o guia com índice e busca.

Prefira uma origem nítida: ampliar ou tratar a imagem não recupera detalhes ausentes no documento.

## 4. Exportar e conferir o pacote

Na quarta etapa, confira o resumo e clique em Exportar ZIP. O lote inclui as telas que reprovaram no QA e as que têm pendências de análise. O relatório indica quais foram exportadas com avisos. Para localizar uma ocorrência antes de exportar, volte à etapa Revisar e use Revisar avisos.

O QA verifica a dimensão final, as proteções, os contornos e os resíduos. Uma reprovação continua visível após a exportação. A geração do ZIP mantém as pendências e as decisões sobre os pixels. Confira os avisos antes do uso operacional.

A preparação das telas precisa estar completa. Confira os arquivos de origem, os recortes e a análise quando o aplicativo pedir nova validação. Uma solicitação de apagar um valor que não tem máscara numérica confirmada precisa ser corrigida. Cancelar o destino permite continuar a revisão. Use um nome novo se o destino já existir.

### Conteúdo do ZIP

- A pasta displays/ contém um PNG sem perdas por tela exportada. Por padrão, inclui também um JPG de qualidade 100. Para exportar apenas as imagens PNG e a planilha, marque Omitir a cópia JPG com perdas.
- Tags.xlsx: tags, valores originais, unidades, coordenadas e nomes dos arquivos correspondentes.
- Por padrão, as imagens usam 3072 × 1806 px, com proporções preservadas e margens quando necessárias. Para incluir apenas PNG e planilha, marque **Omitir a cópia JPG com perdas** em Ajustes do lote.

O PNG preserva os pixels da prévia normalizada. O JPG usa compressão com perdas mesmo em qualidade 100. Prefira o PNG para preservar o texto e os traços.

Antes de salvar, o aplicativo abre o ZIP temporário e confere as imagens, as abas de Tags.xlsx e os vínculos entre a planilha e as imagens. Se essa conferência falhar, leia a mensagem e corrija a causa antes de tentar novamente. Essa verificação do pacote é independente dos avisos de revisão.

Confira quantidade e caminho no relatório. Em Exportação parcial, examine as falhas: o ZIP não representa todas as selecionadas. Corrija e exporte novamente para outro nome. Abrir pasta de destino mostra onde foi salvo.

Depois de mudar a revisão, o resultado anterior fica identificado como histórico. Exporte novamente para obter um pacote com a análise atual.

## Tags e inventário

Tags.xlsx acompanha obrigatoriamente o ZIP. A aba Tags traz as ocorrências elegíveis pela geometria final, inclusive tags literais sem normalização, tela, valor original e unidade associados, posição e tamanho normalizados e em pixels, e nomes de PNG/JPG. As leituras originais são conservadas na planilha mesmo quando retiradas da imagem. Coordenadas normalizadas usam 0 a 1 e se referem ao canvas final.

Uma tag pode ter várias ocorrências. Valor ou unidade podem ficar vazios sem uma associação única comprovada. Confira Associação para o inventário para corrigir o vínculo.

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

Use Revisar avisos para consultar os achados. Continuar com avisos permite seguir para o resumo sem resolver cada ocorrência. Continuar para exportação aparece quando o lote já foi validado. Recolher revisão amplia as imagens; Mostrar revisão devolve o painel sem perder o contexto.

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

Confira a mensagem de erro e a disponibilidade da origem e do destino. Avisos de QA permitem exportar. Para tags ausentes, confira se a análise terminou e os identificadores aparecem em Ver tags. Ajuste classificação ou associações. Confira o lote exportado e abra Tags.xlsx no ZIP novo, não em um resultado anterior.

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
- Alt+↑ / Alt+↓ com a fila focada: percorrer pendências somente na tela atual.
- Enter na fila: abrir a ocorrência. Tab: percorrer campos sem aplicar.
- Esc: cancelar o arrasto ou sair do modo; ao fechar uma edição alterada, decidir sobre o rascunho.

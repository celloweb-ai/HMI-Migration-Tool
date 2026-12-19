# HMI Migration Tool — Guia de uso

## Comece aqui

O HMI Migration Tool prepara fundos de sinóticos para a montagem de objetos no PI Vision. O fluxo tem quatro etapas: Selecionar telas → Delimitar display → Revisar → Exportar.

A limpeza padrão é automática, preservando geometria, identificadores estáticos, contornos e unidades. O perfil de saída é fixo em 3072 × 1806 px, com proporções preservadas. Cada tela recebe PNG sem perdas e JPG de qualidade 100; o mesmo ZIP inclui Tags.xlsx.

### Seu primeiro pacote

1. Use Adicionar arquivos e marque somente as telas que pretende migrar.
2. Avance para Delimitar display, confira o recorte de cada tela e inclua o título do sinótico.
3. Clique em Confirmar recortes. A preparação começa automaticamente; acompanhe o OCR e as comparações prontas.
4. Em Revisar, confira a normalizada e corrija exceções de análise ou associações indicadas.
5. Avance para Exportar, clique em Exportar ZIP, escolha o destino e confira o relatório e o pacote.

Os arquivos de origem são preservados. Salve uma sessão antes de encerrar ou iniciar outro trabalho para retomar recortes e correções de análise.

## Instalar e preparar

Use o instalador MSI/EXE ou a pasta completa do portátil. No portátil, execute HMI_Migration_Tool.exe sem separar o executável dos arquivos de apoio. Os componentes do OCR acompanham o pacote.

### ZIP baixado no Windows

Antes de extrair, abra as Propriedades do ZIP, marque Desbloquear quando essa opção aparecer e aplique. No PowerShell, a alternativa é o comando abaixo; substitua pacote.zip pelo nome baixado.

~~~powershell
Unblock-File -LiteralPath '.\pacote.zip'
~~~

Extraia o ZIP e execute Desbloquear.cmd na pasta extraída. O auxiliar desbloqueia os arquivos do pacote sem alterar políticas globais do Windows. Downloads com gh run download e distribuição por compartilhamento interno ou Intune são alternativas previstas pela equipe responsável.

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

O recorte é livre. O app encaixa o conteúdo proporcionalmente no perfil fixo; não é necessário forçar 16:9 ou escolher resolução.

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

Confira cada selecionada na comparação. A limpeza retira automaticamente leituras confirmadas ou já solicitadas com prova numérica, modos MOS/M/M*/MSUO/ASUO e alarmes exatos L/LL/H/HH confirmados. Unidades são sempre mantidas, inclusive `%`, L e h. Texto ou caixa genérica sem prova não autoriza apagar números estáticos.

Campos compostos são separados por geometria numérica comprovada ou pela tinta da origem. Se não houver separação segura, a retirada fica bloqueada para corrigir a análise. Tags, identificadores estáticos e áreas Proteger conservam prioridade.

### Cabeçalho, fila e editor

O cabeçalho identifica a tela atual, sua preparação, a qualidade vigente e o progresso do lote. Uma tela pronta pode ser revisada enquanto outras continuam em preparação. Bloqueios conhecidos em outras telas aparecem separadamente; a análise restante pode revelar novos problemas. Qualidade desatualizada não equivale a aprovação.

- Pendências reúne problemas de origem, preparação, reconhecimento e qualidade. Todas as regiões inclui as demais ocorrências elegíveis pelo recorte.
- Escopo começa em Esta tela. Próxima pendência e Alt+↑/↓ respeitam esse alcance, sem sair automaticamente da tela atual. Ver no lote amplia explicitamente a busca; Retornar ao ponto anterior recupera o foco e o enquadramento quando origem e recorte continuam compatíveis.
- Um clique na fila ou numa região da original abre diretamente o editor. Sobreposições oferecem uma lista de candidatos. Falhas com localização comprovada abrem a região correspondente; Comparar tela limpa destaques antigos quando o motivo é global.
- Uma associação opcional incerta pode ficar em branco. Ela não bloqueia, por si só, a exportação nem autoriza apagar pixels.
- Ver tags abre uma consulta temporária. Voltar à revisão preserva o contexto. Diagnóstico e O que é preservado? ficam em Mais.

Não há escolhas rotineiras de Manter/Retirar nem remoção coletiva por categoria. Corrija a análise ou proteja conteúdo estático. A imagem preparada representa o sistema em repouso: equipamentos desligados, tanques vazios, alarmes inativos, inibições desativadas e comandos não acionados. Preenchimentos dinâmicos escuros reconhecidos ficam cinza-claros; textos, contornos, graduações e unidades permanecem. PSD usa letras pretas sobre cinza claro quando o preenchimento é comprovado; ESD/PSD/HIPPS mantêm sua identificação.

## Comparar e editar regiões

Dois painéis mostra origem e normalizada lado a lado. Comparação alinha as camadas e permite arrastar a divisória na imagem. Sincronizar zoom é o padrão; percentuais podem diferir pelas dimensões distintas da página original e do canvas final. Use + e −, 100%, Ajustar e ampliar. Ctrl+roda aproxima no cursor; Space+arrastar ou botão do meio move. Na comparação, arraste o fundo para navegar e a divisória para revelar antes/depois.

A barra fica fora da imagem. Selecionar, Proteger área, Adicionar região e Inspecionar por retângulo são modos exclusivos. Mais ferramentas contém a inspeção retangular e Mostrar regiões OCR. Ocultar as caixas mantém a localização por clique; somente a ocorrência escolhida recebe destaque temporário. A normalizada mostra apenas os pixels de saída. No modo Comparação, Voltar à original para desenhar permite criar a região na origem.

### Corrigir um item

1. Selecione a ocorrência na fila ou na imagem. O editor mostra texto, classificação, tratamento previsto, motivo e limites.
2. Corrija o texto ou o tipo. Para criar, escolha Adicionar região → Valor, Tag, Unidade ou Status e arraste sobre a original. Novas tags e status começam vazios. Proteger área cria uma proteção que conserva os pixels após confirmação.
3. Em um Valor composto, Separar valor e unidade mostra a prévia do número a retirar e da unidade a preservar. A ação exige geometria comprovada ou pixels da origem; se falhar, nada é removido. Um rótulo exige aplicar separadamente a classificação Valor antes de tentar separar.
4. Reconhecer texto nesta região atende Valor com campo vazio e sem confirmação numérica. O retorno vai ao rascunho; confira antes de aplicar. Texto reconhecido não equivale a limites numéricos confirmados.
5. Associação para o inventário oferece Tag e Unidade, inclusive Sem associação. Mudar somente o vínculo conserva a decisão de limpeza existente.
6. Aplicar confirma a correção em um único passo de desfazer e atualiza imagem e qualidade. Descartar edição cancela o rascunho. Voltar à lista retorna à fila. Excluir marcação remove somente a ocorrência da análise, preservando a origem.

Inclusões e edições ficam em rascunho até Aplicar. Rascunhos não entram na sessão, inventário ou ZIP. Ao salvar, validar, navegar ou fechar uma edição alterada, escolha Aplicar e prosseguir, Descartar e prosseguir ou Continuar editando. Uma tag real chamada TAG-000 pode ser confirmada normalmente; o texto isolado não torna uma ocorrência provisória. Respostas antigas de OCR e validação não substituem uma edição atual.

## Tratamento automático da imagem

A preparação não exige escolher modos, alarmes ou unidades. Preenchimentos escuros só passam a claros quando o formato e o contexto comprovam o componente; a proximidade de uma tag não autoriza apagar outro símbolo. Contornos, textos, tubulações, unidades e áreas Proteger continuam preservados.

O modelo v12 auxilia automaticamente o clareamento de preenchimentos neutros. Ele já está no executável; não há arquivo de modelo a instalar ou configuração a escolher. O OCR continua responsável por reconhecer tags, valores e unidades. Resultados compatíveis são reaproveitados ao revisar e exportar. Se a preparação falhar, use Tentar novamente na tela indicada; a exportação aguarda uma preparação válida.

Sessões antigas revalidam a análise na versão vigente do pipeline. Preferências ou escolhas conflitantes com a política automática são migradas; uma opção antiga de retirada de unidades não permite apagá-las.

### Ajustes do lote e regras da estação

Em Ajustes do lote, Tratar imagem degradada usa intensidade conservadora de 15%. O fundo pode ser personalizado. Experimente na tela em foco: mover o seletor de cor não reaplica o lote. Aplicar ao lote (N) informa o alcance, confirma uma revisão e uma operação de desfazer. Descartar prévia recompõe fundo, contraste e ajustes confirmados.

Restaurar aparência afeta os filtros e o fundo do rascunho, mantendo recortes, OCR, correções e regras da estação. Confirme o resultado para aplicar. Ajustes antigos que ainda influenciam a imagem são identificados; confira a aparência ao retomar uma sessão legada.

Em Mais → Regras da estação, use uma regra por linha: texto exato ou prefixo com asterisco final. O curinga isolado, mais de 64 regras ou mais de 4.096 caracteres são rejeitados integralmente. Verificar candidatos no lote executa as mesmas condições de identificação do processamento e permite inspecionar cada candidato. Confira um identificador mal classificado como rótulo antes de confirmar; tags, proteções e marcações manuais preservadas são excluídas pelo motor. As regras pertencem ao projeto. Restaurar regras da estação é uma operação separada de Restaurar aparência.

Passe o cursor sobre botões, ícones e campos para obter ajuda contextual. Controles desabilitados também explicam sua função e os pré-requisitos. F1 abre o guia com índice e busca.

Prefira uma origem nítida: ampliar ou tratar a imagem não recupera detalhes ausentes no documento.

## 4. Exportar e conferir o pacote

Na quarta etapa, Exportar, confira o resumo do lote e clique em Exportar ZIP. O app acompanha a fila e verifica origem, recorte, análise, política automática e QA. Se houver bloqueio, use Revisar impedimentos e confira a tela ou região indicada.

Verificação de qualidade (QA) é a análise automática: confere dimensão final, proteções, contornos e resíduos detectados. Ela ajuda a localizar problemas e complementa a sua conferência visual.

Após a aprovação, escolha nome e pasta do ZIP. Cancelar o destino permite continuar a revisão. Use um nome novo se o destino já existir.

### Conteúdo do ZIP

- displays/: um PNG sem perdas e um JPG de qualidade 100 por tela efetivamente exportada.
- Tags.xlsx: tags, valores originais, unidades, coordenadas e nomes dos arquivos correspondentes.
- As imagens usam 3072 × 1806 px, com proporções preservadas e margens quando necessárias. PNG e JPG acompanham o mesmo pacote.

O PNG preserva os pixels da prévia normalizada. JPG continua com perdas mesmo em qualidade 100; prefira PNG para maior fidelidade de texto e traços.

Confira quantidade e caminho no relatório. Em Exportação parcial, examine as falhas: o ZIP não representa todas as selecionadas. Corrija e exporte novamente para outro nome. Abrir pasta de destino mostra onde foi salvo.

Depois de mudar a revisão, o resultado anterior fica identificado como histórico. Exporte novamente para obter um pacote com a análise atual.

## Tags e inventário

Tags.xlsx acompanha obrigatoriamente o ZIP. A aba Tags traz as ocorrências elegíveis pela geometria final, inclusive tags literais sem normalização, tela, valor original e unidade associados, posição e tamanho normalizados e em pixels, e nomes de PNG/JPG. As leituras originais são conservadas na planilha mesmo quando retiradas da imagem. Coordenadas normalizadas usam 0 a 1 e se referem ao canvas final.

Uma tag pode ter várias ocorrências. Valor ou unidade podem ficar vazios sem uma associação única comprovada. Confira Associação para o inventário para corrigir o vínculo.

Para editar regiões em planilha ou integrar outro fluxo, use Arquivo → Inventário → Exportar inventário… em CSV UTF-8, XLSX ou JSON. Esse inventário de edição é diferente de Tags.xlsx.

Reimporte por Importar inventário… na mesma revisão. Use o inventário para corrigir análises e coordenadas finais, normalizadas ou em pixels; se alterar as duas representações, elas precisam concordar. Unidades e identificadores estáticos não podem ser reclassificados para retirada. Campos de decisão obedecem à política automática. Preserve identidades, revisão, assinatura da origem, campos source_* e o campo geometry. Não reaproveite linhas de regiões excluídas. Inventários antigos incompatíveis devem ser reexportados. Uma importação rejeitada não aplica parte das alterações.

Os campos unit, value e policy_action são derivados e servem somente para consulta: editá-los não muda a revisão. Corrija associações em Associação para o inventário. No CSV, preserve text_encoding; essa marca permite recuperar com segurança o texto escapado contra fórmulas. O XLSX conserva esses campos como texto.

## Sessões, privacidade e preferências

Arquivo → Salvar sessão, ou Ctrl+S, grava .pivision com seleção, recortes, regiões, associações e correções. O ponto ao lado de Salvar sessão indica alterações não salvas. Arquivo → Abrir sessão retoma o trabalho; Ctrl+O abre origens.

A sessão referencia as origens, sem incorporá-las. Mantenha os arquivos disponíveis nos caminhos usados. A retomada revalida o necessário; uma origem modificada pode exigir nova preparação e conferência.

Arquivo → Nova sessão inicia outro trabalho após a confirmação de descarte quando necessária. Desfazer e Refazer corrigem alterações. Salvar a sessão não gera o ZIP; exportar não substitui salvar a sessão.

Preferências reúne idioma e tema. A ajuda acompanha o idioma escolhido. Em Privacidade, Desativar cache em disco (somente RAM) evita o cache automático em disco; Limpar cache de OCR retira resultados armazenados para refazê-los quando necessário.

Essas ações de cache não removem origens, sessões ou pacotes salvos explicitamente. O processamento das imagens e o reconhecimento de texto ocorrem localmente.

## Resolver problemas

### Arquivo recusado ou origem não encontrada

Confira formato e regra de um documento ou lote de imagens. Separe TIFF multipágina e use mídia raster para figuras vetoriais do Word. Se a origem de uma sessão estiver ausente, restaure o caminho salvo ou inicie outro trabalho com a origem disponível; a sessão não contém o documento.

### OCR demorado, interrompido ou com falha

Marque somente as telas necessárias e acompanhe a tela em foco. Leia o progresso antes de pedir outra análise. Cancelar mantém o concluído; Retomar preparação ou Tentar novamente recupera o pendente. Se faltar um componente, extraia novamente o pacote completo e confira a mensagem.

### Sobrou valor, cor, triângulo ou houve corte

Compare em 100% com a origem. Confira caixa, tipo, confirmação e associações. Corrija ou reexecute o OCR local da leitura. Para conteúdo estático, use Proteger área abrangendo o que precisa ficar intacto. Desfaça uma correção incorreta e confira a nova prévia.

### Exportação bloqueada, Excel vazio ou resultado antigo

Leia o bloqueio e use Revisar impedimentos para corrigir a análise sem autorizar máscaras genéricas. Para tags ausentes, confira se a análise terminou e os identificadores aparecem em Ver tags. Ajuste classificação ou associações. Confira o lote exportado e abra Tags.xlsx no ZIP novo, não em um resultado anterior.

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
- Alt+↑ / Alt+↓ com a fila focada: percorrer pendências no escopo atual.
- Enter na fila: abrir a ocorrência. Tab: percorrer campos sem aplicar.
- Esc: cancelar o arrasto ou sair do modo; ao fechar uma edição alterada, decidir sobre o rascunho.
- Ctrl ou Shift ao selecionar regiões: ampliar a seleção.
- Delete fora de campos de texto: excluir marcação da análise; Ctrl+Z desfaz a operação confirmada. Ao digitar, Delete edita somente o texto e Enter não aciona a ação global.

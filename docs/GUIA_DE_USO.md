# HMI Migration Tool — Guia de uso

## Comece aqui

O HMI Migration Tool prepara fundos de sinóticos para a montagem de objetos no PI Vision. O fluxo tem três etapas: Selecionar telas → Delimitar display → Revisar e exportar.

A configuração inicial conserva a aparência da origem. O perfil de saída é fixo em 3072 × 1806 px, com proporções preservadas. Cada tela recebe PNG sem perdas e JPG de qualidade 100; o mesmo ZIP inclui Tags.xlsx.

### Seu primeiro pacote

1. Use Adicionar arquivos e marque somente as telas que pretende migrar.
2. Avance para Delimitar display, confira o recorte de cada tela e inclua o título do sinótico.
3. Clique em Confirmar recortes. A preparação começa automaticamente; acompanhe o OCR e as comparações prontas.
4. Confira a normalizada, decida o que manter ou retirar e resolva os bloqueios indicados.
5. Clique em Exportar ZIP, escolha o destino e confira o relatório e o pacote.

Os arquivos de origem são preservados. Salve uma sessão antes de encerrar ou iniciar outro trabalho para retomar recortes e decisões.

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
- Retirar interface da estação controla a retirada de barras e bordas do supervisório, preservando o título. Confira seu efeito na comparação.

O recorte é livre. O app encaixa o conteúdo proporcionalmente no perfil fixo; não é necessário forçar 16:9 ou escolher resolução.

Clique em Confirmar recortes depois de conferir as selecionadas. A ação valida os recortes, abre a revisão e inicia automaticamente a preparação do lote.

## Preparação automática

A tela em foco recebe prioridade. Revise cada comparação pronta enquanto o restante continua em segundo plano. O progresso informa quantas telas estão prontas e a fase real.

- Reconhecendo texto (OCR): o app está analisando a escrita da origem.
- Reutilizando OCR: há um reconhecimento compatível disponível.
- Preparando comparação: a imagem normalizada e suas proteções estão sendo calculadas.

Voltar e avançar com os mesmos recortes reaproveita análises válidas. Alterar uma decisão ou ajuste visual atualiza a prévia; mudar origem ou recorte pode exigir nova análise da tela afetada.

Cancelar preserva o concluído. Use Retomar preparação ou Tentar novamente quando aparecerem. O cancelamento ocorre entre chamadas de processamento; uma chamada em execução pode precisar terminar.

Se uma tela falhar, leia o erro antes de repetir. Reanalisar recupera uma análise ausente, desatualizada ou com falha; não é necessário iniciar OCR manualmente após Confirmar recortes.

## 3. Revisar e decidir

Confira cada selecionada. O OCR sugere regiões e associações, mas pode perder caracteres ou confundir leituras, unidades e rótulos. Compare com a origem antes de autorizar uma retirada.

### Pendências

- Revisar pendências mostra quantos itens precisam de conferência na tela atual. Somente pendências filtra a lista; Todos os elementos permite conferir decisões já tomadas.
- Próxima pendência destaca outro item. Em Mais opções de revisão, escolha se a navegação percorre esta tela ou as telas selecionadas.
- Clique na linha de um elemento para destacá-lo. Se houver caixas sobrepostas, escolha o elemento correto na lista.
- Manter conserva a ocorrência selecionada. Retirar confirma sua retirada; a unidade associada fica preservada. A decisão atual aparece abaixo dos botões.
- Corrigir região e associação reúne a separação entre número e unidade e a correção dos vínculos de tag e unidade.
- Mais opções de revisão → Selecionar várias regiões na imagem seleciona caixas por retângulo. Ctrl ou Shift amplia a seleção; selecionar não altera a imagem.
- Aplicar a vários itens fica recolhido. Escolha o grupo, Manter ou Retirar e o alcance. Conferir alterações mostra quantos itens serão alterados em quantas telas; Confirmar alterações aplica a proposta. Itens duvidosos e decisões manuais de preservação não são removidos em lote. Ctrl+Z desfaz a aplicação.

Um candidato conservado por dúvida não é automaticamente uma remoção solicitada. A validação diferencia avisos de bloqueios. Não confirme conteúdo duvidoso apenas para esvaziar a lista.

### MOS e alarmes opcionais

Abra MOS e alarmes (opcional). Cada ocorrência tem sua própria opção Retirar: marcar confirma a retirada; desmarcar mantém no sinótico. Localizar destaca aquela ocorrência. As escolhas são salvas na sessão e respeitadas pelo PNG/JPG.

A lista inclui modos reconhecidos M, M*, MOS, MSUO e ASUO e limites de alarme L, LL, H e HH. L ou h usados como unidade de engenharia permanecem separados dessas decisões.

Tags, unidades, título e selos são protegidos. A limpeza pode neutralizar a indicação acionada de PSD/ESD/HIPPS e estados de bombas, preservando sua identificação. Confira válvulas, tubulações, níveis, contornos e graduações na normalizada.

## Comparar e editar regiões

Dois painéis mostra origem e normalizada lado a lado. Comparação alinha as camadas e permite arrastar a divisória na imagem. Sincronizar zoom é o padrão; percentuais podem diferir porque a página original e o canvas final têm dimensões diferentes.

Use + e −, 100%, Ajustar e a ampliação da própria imagem. Ctrl+roda aproxima no cursor. Space+arrastar ou botão do meio move a imagem. Na comparação, arraste o fundo para navegar e a divisória para revelar antes/depois.

As caixas coloridas de seleção aparecem na original. A normalizada mostra os pixels de saída sem desenhar essas caixas, mesmo com o cursor sobre a imagem. Uma marca também presente no PNG faz parte do resultado e precisa ser revisada.

### Corrigir um item

- Use Preservar área e desenhe sobre o símbolo ou texto na original. O tipo Proteger tem prioridade sobre a limpeza.
- Para uma leitura ausente, use Marcar valor, enquadre apenas a leitura e abra sua edição. Informe o número correto ou use Reconhecer texto (OCR) na caixa vazia quando disponível.
- Uma caixa genérica sem confirmação numérica não autoriza apagar conteúdo. Confira texto e limites antes de marcar a retirada.
- Separar valor e unidade, ou Separar número e unidade na edição, permite conservar a unidade. Retirar valor e unidade é uma decisão explícita diferente.
- Tag e unidade desta leitura corrige a associação da ocorrência, também usada no inventário e na planilha.
- Delete exclui a caixa da revisão; não é uma borracha. Use Manter ou Confirmar retirada para decidir a saída e Ctrl+Z para corrigir uma exclusão.

## Ajustes da imagem

A aparência original é o ponto de partida. Em Ajustes da imagem → Ajustes Avançados, Tratar imagem degradada aplica redução conservadora de ruído. Deixe desligado em fontes limpas e confira traços finos e texto.

Personalizar cor do fundo permite combinar o canvas com o destino. Confira contraste de textos, linhas e selos ao mudar a cor. A alteração não substitui revisar as proteções.

Sessões antigas podem trazer ajustes legados ativos. O app os identifica; Restaurar ajustes volta ao padrão de imagem em um passo reversível. Esse comando não substitui conferir seleção e recortes.

Ampliar ou tratar uma imagem não recupera detalhes ausentes na origem. Prefira uma origem nítida e evite comprimi-la novamente antes de importar.

## Exportar e conferir o pacote

Na própria etapa Revisar e exportar, clique em Exportar ZIP. O app acompanha a fila e verifica origem, recorte, análise, decisões obrigatórias e QA. Se houver bloqueio, use Revisar pendência e confira a tela ou região indicada.

QA é a verificação automática de qualidade: confere dimensão final, proteções, contornos e resíduos detectados. Ela ajuda a localizar problemas e complementa a sua conferência visual.

Após a aprovação, escolha nome e pasta do ZIP. Cancelar o destino permite continuar a revisão. Use um nome novo se o destino já existir.

### Conteúdo do ZIP

- displays/: um PNG sem perdas e um JPG de qualidade 100 por tela efetivamente exportada.
- Tags.xlsx: tags, valores originais, unidades, coordenadas e nomes dos arquivos correspondentes.
- As imagens usam 3072 × 1806 px, com proporções preservadas e margens quando necessárias. PNG e JPG acompanham o mesmo pacote.

O PNG preserva os pixels da prévia normalizada. JPG continua com perdas mesmo em qualidade 100; prefira PNG para maior fidelidade de texto e traços.

Confira quantidade e caminho no relatório. Em Exportação parcial, examine as falhas: o ZIP não representa todas as selecionadas. Corrija e exporte novamente para outro nome. Abrir pasta de destino mostra onde foi salvo.

Depois de mudar a revisão, o resultado anterior fica identificado como histórico. Exporte novamente para obter um pacote com as decisões atuais.

## Tags e inventário

Tags.xlsx acompanha o ZIP automaticamente. A aba Tags traz tela, tag, valor original, unidade, posição e tamanho normalizados e em pixels, e nomes de PNG/JPG. Coordenadas normalizadas usam 0 a 1 e se referem ao canvas final.

Uma tag pode ter várias ocorrências. Valor ou unidade podem ficar vazios sem uma associação única comprovada. Confira Tag e unidade desta leitura para corrigir o vínculo.

Para editar regiões em planilha ou integrar outro fluxo, use Análise e tags → Inventário → Exportar inventário… em CSV UTF-8, XLSX ou JSON. Esse inventário de edição é diferente de Tags.xlsx.

Reimporte por Importar inventário… na mesma revisão. É possível editar texto, tipo, decisão e coordenadas finais, normalizadas ou em pixels; se alterar as duas representações, elas precisam concordar. Preserve identidades, revisão, assinatura da origem, campos source_* e o campo geometry. Não reaproveite linhas de regiões excluídas. Inventários antigos incompatíveis devem ser reexportados. Uma importação rejeitada não aplica parte das alterações.

Os campos unit, value e policy_action são derivados e servem somente para consulta: editá-los não muda a revisão. Corrija associações em Tag e unidade desta leitura. No CSV, preserve text_encoding; essa marca permite recuperar com segurança o texto escapado contra fórmulas. O XLSX conserva esses campos como texto.

## Sessões, privacidade e preferências

Arquivo → Salvar sessão, ou Ctrl+S, grava .pivision com seleção, recortes, regiões, decisões e ajustes. O ponto ao lado de Salvar sessão indica alterações não salvas. Arquivo → Abrir sessão retoma o trabalho; Ctrl+O abre origens.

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

Compare em 100% com a origem. Confira caixa, tipo, decisão e associações. Corrija ou reexecute o OCR local da leitura. Para conteúdo estático, use Preservar área abrangendo o que precisa ficar intacto. Desfaça uma decisão incorreta e confira a nova prévia.

### Exportação bloqueada, Excel vazio ou resultado antigo

Leia o bloqueio e use Revisar pendência; confirme apenas remoções verificadas. Para tags ausentes, confira se a análise terminou e os identificadores aparecem em Tags originais. Ajuste classificação ou associações. Confira o lote exportado e abra Tags.xlsx no ZIP novo, não em um resultado anterior.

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
- Alt+↑ / Alt+↓ na revisão de elementos: percorrer pendências.
- Alt+K / Alt+R na revisão de elementos: manter ou confirmar retirada permitida.
- Ctrl ou Shift ao selecionar regiões: ampliar a seleção.
- Delete: excluir região da revisão; Ctrl+Z desfaz.

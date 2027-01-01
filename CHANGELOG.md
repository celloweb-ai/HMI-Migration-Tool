# Histórico — HMI Migration Tool

Consulte o [estado atual](docs/ESTADO_ATUAL.md) para conferir a validação e a distribuição.

## 4.1.14 — integração seletiva da auditoria

- Preserva a arquitetura e os recursos da 4.1.13; renderização 42 e sessões 37, com reconhecimento 41.
- Limpeza cromática transacional, revisão de componentes verdes/azuis e proteções por ocorrência.
- Preserva tubulações comprovadas na origem quando um ícone de alarme cruza a linha, mantendo o alcance da limpeza do ícone.
- Limites de importação/inventário e identidade da exportação incluem contexto e avisos atuais.
- Evidência de interface vinculada ao executável e estados; proveniência de build e gate de modelo reforçados.
- Limita a altura do guia de uso após redimensionamentos e verifica a visibilidade da ação Fechar na captura da ajuda.
- Descoberta do CRT x64 em instalações compatíveis do Visual Studio, conservando verificação de assinatura e bytes.

Consulte as [notas da revisão](docs/RELEASE_4.1.14.md) e os [critérios de QA](docs/QA_4.1.14.md). Os resultados serão identificados pelos manifestos da distribuição correspondente.

## 4.1.13 — revisão, OCR e proteção de alarmes

- O pipeline 41 verifica a preservação de alarmes, unidades e contornos. O OCR 40 trata a leitura de corrente nos campos SP e PV.
- A revisão mostra o efeito das decisões, mantém o foco e oferece navegação por teclado. A exportação compara cada PNG com a prévia aprovada.
- O cache e a retomada dos testes verificam a integridade das entradas e saídas. Consulte as [notas da versão](docs/RELEASE_4.1.13.md) e os [critérios de QA](docs/QA_4.1.13.md).

## 4.1.12 — integridade da exportação e revisão guiada

- O pipeline 39 verifica a ação aplicada a cada ocorrência e impede a gravação do ZIP quando detecta perda de unidades, contornos ou áreas protegidas. Uma medição sem prova suficiente impede a certificação integral.
- A revisão indica a decisão vigente e a próxima ação disponível. A retomada respeita a seleção, os atalhos do editor preservam o foco e a exportação parcial identifica as telas que falharam.
- Sessões detectam gravações concorrentes e revalidam decisões após mudanças na origem. O inventário diferencia as ações do operador das reclassificações automáticas.
- A inspeção reutiliza a codificação de estágios idênticos. A fila de revisão agrupa os avisos por tela e compartilha a verificação de versão por arquivo de origem.

Consulte as [notas da versão](docs/RELEASE_4.1.12.md) e os [critérios de verificação](docs/QA_4.1.12.md).

## 4.1.11 — limpeza de campos e verificação de contornos

- O pipeline 38 separa leituras de suas unidades em campos comuns e invertidos. A remoção de valores preserva o percentual das válvulas e as unidades junto às indicações de ajuste.
- A verificação distingue estados variáveis de legendas permanentes, confere alarmes e votações e verifica a continuidade dos contornos junto a comandos e botões da estação.
- A sugestão de recorte e o título das telas foram revistos. O histórico das decisões acompanha a versão de processamento.

Consulte as [notas da versão](docs/RELEASE_4.1.11.md) e os [critérios de verificação](docs/QA_4.1.11.md).

## 4.1.10 — revisão dos elementos e proteção das unidades

- A revisão destaca o elemento na imagem original e reúne as decisões da tela atual. **Manter na imagem** e **Remover da imagem** indicam o efeito de cada escolha.
- **Revisar bloqueio** leva à ocorrência que exige atenção. Nos campos com valor e unidade, o operador pode conferir a separação antes de remover o número.
- O pipeline 36 aprimora a limpeza de estados, valores junto de unidades e comandos da estação. Também trata as tríades espelhadas e a borda superior dos títulos.
- O nome sugerido para o ZIP de exportação identifica a origem, a página ou quantidade de telas e o horário. O operador pode editar o nome antes de salvar.

Consulte as [notas da versão](docs/RELEASE_4.1.10.md) e os [critérios de verificação](docs/QA_4.1.10.md).

## 4.1.9 — símbolos, revisão e verificação do ZIP

- Português e inglês ficam visíveis em Preferências. A escolha atualiza a interface e o guia de uso na mesma sessão.
- A prévia e a exportação usam as mesmas regras de aparência para válvulas, placas e comandos das bombas. A posição dos equipamentos e as conexões vêm do original.
- A normalização distingue estados em campos de leitura de legendas fixas. Trata também sombras de OCR, dígitos junto à unidade de abertura e resíduos de abas na borda do título.
- A inspeção registra o resultado de cada leitura verificada nos pixels finais. O exportador reabre o arquivo temporário e confere as imagens e a planilha antes de entregar o ZIP.
- Consulte as [notas da versão](docs/RELEASE_4.1.9.md) e os [critérios de reconhecimento e verificação](docs/QA_4.1.9.md).

## 4.1.8 — revisão, OCR e normalização

- O pipeline 34 reconhece leituras com sinal e a unidade scfh. Distingue legendas, limites fixos e estados operacionais pela evidência da imagem.
- Protege ilustrações, contornos e unidades durante a limpeza. A revisão separa avisos de qualidade de erros que impedem a exportação.
- Atualiza a reabertura de documentos e a validação de sessões. A planilha de ocorrências acompanha as imagens exportadas.
- Consulte as [notas da versão](docs/RELEASE_4.1.8.md) e a [regressão das 45 telas](docs/QA_PIPELINE_34.md).

## 4.1.7 — resíduos de OCR, placas uniformes e revisão simplificada

- Leituras truncadas exigem cobertura completa do campo; o QA detecta prefixos decimais omitidos por duas leituras concordantes.
- Placas PSD/ESD/HIPPS usam identificador preto e fundo cinza claro; letras de comando usam quadrados individuais com borda e letra pretas sobre cinza claro.
- O número após SET @ é retirado, preservando a legenda, a unidade e os contornos.
- Tabelas de nível distinguem os índices estáticos NLL1/NLL2/NLL3 das leituras à direita; linhas compostas não resolvidas passam a bloquear o QA.
- Quadrados de diagnóstico usam a mesma superfície vazada; pares verticais de comando preservam o glifo completo da origem.
- Pares L/U à direita da bomba conservam ambas as letras; U e A de sopradores CBE recebem o padrão claro, preservando o glifo e a superfície da placa L.
- Tabelas conservam os dois glifos de mm quando a projeção numérica diverge das caixas de caracteres, inclusive após a revisão da geometria.
- Campos numéricos invertidos recebem preparo de contraste limitado à sua superfície comprovada; leituras elétricas preservam A e V, incluindo sinais negativos.
- Estados em campos digitais próprios e exclamações de alarme são retirados; o seletor CTRL entre estações também é tratado fora do cabeçalho.
- Seleções SEL_A/B/C em campos digitais comprovados seguem a limpeza; um V fraco produzido pelo triângulo ciano não bloqueia a retirada do estado confirmado, mantendo a proteção da unidade elétrica real.
- Estados N_ACK/RESET/N_SEL/PERM/GAS/LIQUID são tratados em campos comprovados, inclusive em tabelas com a tag à esquerda e uma legenda estática entre a tag e o campo.
- Leituras de coluna d'água reconhecidas como mmH20 retiram o número e preservam todos os glifos da unidade original.
- Fragmentos automáticos fracos dentro de BAD não protegem a mesma palavra junto à unidade confirmada; uma letra residual continua bloqueando o QA.
- Comandos isolados junto a bombas e sopradores usam os glifos reais sobre cinza claro, com veto de unidades elétricas e status reconhecidos. Placas com preenchimento preto ou moldura espessa também recebem a superfície uniforme, preservando a identificação.
- A busca da moldura aceita uma pequena margem externa da caixa OCR, mantendo a prova dos quatro lados da placa e o veto de bordas abertas.
- Etapa Revisar inicia recolhida e em Dois painéis; guia bilíngue corrigido, controle Reduzir movimento retirado e cache agrupado em Armazenamento local.
- Pipeline 25 e OCR v23 revalidam análises antigas; pesos v12 permanecem iguais.

## 4.1.6 — fidelidade, revisão guiada e exportação

- MOS e L/LL/H/HH sempre preservados; unidades continuam obrigatórias. MOS e placas UCP/LCP recebem letras escuras em retângulo cinza-claro. Migração de decisões antigas pelo pipeline 24 e reconhecimento v22.
- Leituras fortes vistas somente na conferência secundária agendam dois novos OCRs, com campo, tag e unidade comprovados. Recortes preservam sinais; células A/R usam os limites reais do quadro cinza antes do preparo de contraste.
- Compostos com percentual e comando A/M usam as caixas de caracteres reais para localizar a leitura, sem usar o centro da caixa longa nem retirar a unidade ou o comando.
- QA verifica tinta de leituras não confirmadas e marcadores inválidos mesmo depois da conversão para cinza, amplia a cobertura de arestas e sinaliza limites de auditoria. Cabeçalhos internos não qualificam como barras; sombras de pontuação só são retiradas no CTRL comprovado.
- Operação guiada pela próxima ação, fila de pendências antes da navegação, painel recolhível e animações suaves com preferência para reduzir movimento. Ajuda alcançável por teclado, clique e hover.
- Tabelas de limites aceitam cabeçalho singular e separador de dois-pontos, conservando legendas, unidades e grades. Identificadores e votações de tabelas AFDS exigem contexto para serem preservados como conteúdo estático.
- Análise de preenchimentos usa propostas em fluxo limitado, plano transacional de até 256 regiões e orçamento explícito de memória; os pesos v12 permanecem iguais.
- Prévia, PNG e JPG obrigatoriamente em branco, preto e tons de cinza, com QA de cores executado sobre os pixels finais.
- Retirada automática de SBY/DTY e dos números em tabelas identificadas de limites de nível, preservando siglas, unidades e grade.
- Campos variáveis de TRIP MULTIPLIER e STANDBY SELECTOR identificados são esvaziados; títulos, legendas, molduras e referências OCR no inventário são mantidos.
- Correção de resíduos numéricos, horários parcialmente protegidos, fragmentos ciano e células vermelhas com glifos pretos.
- Leitura NaN com unidade adjunta e temporizador com unidade sec; texto explicativo não é tratado como seta de navegação.
- Limpeza de controles recompõe o cinza do canvas e não usa o creme das setas vizinhas.
- Quadrados repetidos de status recebem contornos cinza uniformes e interior claro, incluindo molduras muito pálidas. A identificação exige contexto e molduras fechadas compatíveis.
- Letras de células de comando são conservadas a partir da imagem original; a posição na grade não autoriza inventar uma letra nem corrigir o texto OCR.
- Recuperação de leituras lph/Iph e da separação de 0.19 mm/s; limpeza contextual de NORMAL/TRIP e marcadores vermelhos de leitura inválida, preservando unidades e traços externos.
- Pendências somente na tela atual, navegação anterior/próxima, destaque piscante na original e decisões com recálculo obrigatório da qualidade.
- Retirados os modos e caminhos exclusivos de seleção pela imagem, proteção nova, criação e inspeção retangular. Proteções automáticas e legadas continuam válidas.
- OCR com progresso de inferência, sem círculo; dois painéis após o reconhecimento. Exportação centralizada e responsiva com uma única ação ZIP, contendo PNG, JPG e Tags.xlsx.

## 4.1.5 — modelo v12 de preenchimentos integrado

- Modelo ONNX v12 incorporado ao executável, sem instalação ou configuração adicional. A promoção modifica somente metadados de identificação e conserva o grafo e os pesos validados.
- Clareamento neutro usa a fonte preparada pelo render, limiar 0,95, veto de textos e proteções e preservação de bordas. Falhas são transacionais e bloqueiam a revisão até recuperação.
- Cache limitado de escores por fonte, modelo e política; identidade do modelo participa da revisão/exportação sem invalidar OCR compatível. Orçamento de memória da exportação ajustado.
- Prévia, QA e exportação compartilham o modelo. ZIP conserva PNG sem perdas, JPG qualidade 100 e Tags.xlsx com valores originais, unidades e coordenadas.
- Preservadas as mudanças da revisão UX Rev02: fila de exceções, editor com rascunho, escopo e prévia dos ajustes de lote, sem substituição das alterações em andamento.
- Regressões públicas de inferência real, cache, proteção, falhas e promoção; testes locais contra referências congeladas e documentos privados. Veja [contrato e validação](docs/INTEGRACAO_MODELO_V12.md).
- Pontas de sinais tracejados em caixas OCR deixam de ser contadas como tinta numérica/de status; a conclusão das bordas das letras conserva os mesmos contornos comprovados na origem. Unidades continuam protegidas e resíduos reais continuam bloqueando o ZIP.
- Seletores superiores da estação com contexto `CTRL:` também são retirados sem legenda de módulo. Molduras comprovadas incluem a limpeza do antialiasing fraco, preservando o título e áreas protegidas. Veja [correção e regressões](docs/CORRECAO_CONTORNOS_E_NAVEGACAO_4.1.5.md).

## 4.1.4 — limpeza automática e quatro etapas

- Limpeza localizada de alertas quadrados vermelhos junto a válvulas e de franjas de leituras confirmadas em campos claros.
- Letras R/U/T/O em quatro quadrados vazados cinza, com correção contextual do reconhecimento de O como L/0.
- Detecção dos espaçamentos reais entre as quatro células e recuperação da separação entre valor e unidade quando a confirmação OCR sobrepõe suas caixas.
- Neutralização de preenchimentos cinza comprovados de válvulas e remoção de ponteiros de nível achatados na base.
- Leituras confirmadas ou solicitadas com prova numérica, BAD, modos M/M*/MSUO/ASUO e alarmes exatos L/LL/H/HH confirmados seguem a limpeza automática. Unidades são sempre preservadas, inclusive L/h e %, e áreas Proteger mantêm prioridade.
- Política operacional central para GUI, prévia, revisão, inventário e exportação; decisões antigas conflitantes são migradas. Retirada de unidades por flag legado, inventário ou atalho fica impedida. Compostos exigem separação comprovada para manter o sufixo.
- Seleções são destacadas na original; a normalizada permanece fiel aos pixels de saída, inclusive durante a interação, evitando marcas ciano de revisão sobre o sinótico.
- Fluxo Selecionar → Delimitar → Revisar → Exportar, com quarta etapa dedicada ao resumo e à validação do ZIP. Pendências reúne apenas exceções e correções de análise; controles rotineiros Manter/Retirar, categorias em lote e seus atalhos foram retirados.
- Sincronização de zoom alinha imediatamente a região do processo, inclusive em Ajustar. A comparação usa somente a divisória interna, sem slider duplicado.
- PSD branco sobre cinza escuro é convertido em letras pretas sobre cinza claro, mantendo contornos, antialias, identificador e áreas Proteger.
- A limpeza de navegação aceita caixas OCR que incluem o bisel; válvulas com apenas uma metade preenchida exigem prova do contorno espelhado antes da limpeza. Percentuais confirmados com caixa recortada não deixam tinta pela metade.
- Mensagem de importação revisada para descrever a preparação de sinóticos e os formatos aceitos. Pipeline atualizado para 17, com revalidação das sessões e migração das decisões conflitantes para a política automática.
- Identidade do reconhecimento atualizada para revalidar classificações antigas, mantendo identidades de ocorrência e proteções compatíveis.
- Auditoria de ruídos com dois auditores e um verificador: proteção contra a fonte original, recuperação local de leituras e M*, QA de tinta fraca, preservação de trilhos e tubulações e limpeza completa da base de bombas. Veja os [achados e controles de regressão](docs/AUDITORIA_RUIDOS_4.1.4.md).
- Recuperação local comprovada de MSUO com a moldura completa, sem converter globalmente a palavra MSU; a identidade da ocorrência é conservada durante a migração de decisões e o reconhecimento passa a v10.
- QA da barra de ferramentas distingue branco de ícones azuis sem retocar o antialias legítimo do título.
- A captura das bordas confirmadas na fonte preserva a prova antes de limpar valores; a remoção posterior respeita unidades e áreas Proteger sem aceitar molduras abertas por critérios mais permissivos.
- Ajuda substituída por guia completo em português e inglês, com 13 assuntos, índice adaptável, busca sem distinção de acentos e atalhos F1/Esc/Ctrl+F. O app incorpora os mesmos arquivos Markdown do pacote para manter as instruções sincronizadas.
- Preenchimentos cinza escuros comprovados de níveis, válvulas, atuadores e campos circulares passam a claros sem apagar texto, unidades, contornos ou graduações.
- Colunas de nível completamente preenchidas são reconhecidas por trilhos, tampas, graduações e contexto do vaso, preservando esses elementos ao clarear o interior. A prova específica não libera a limpeza de headers abertos ou traços alongados.
- O QA usa a mesma margem de proteção do antialias das unidades aplicada pela limpeza, evitando contar uma borda de `%` preservada como resíduo do número adjacente. Dígitos efetivamente restantes continuam bloqueando a exportação.
- Indicador vermelho pulsante durante OCR ativo e barra ligada ao progresso real da preparação; ajuda contextual em botões, ícones e campos, inclusive desabilitados.
- ZIP obrigatório com PNG sem perdas, JPG de qualidade 100 e Tags.xlsx consolidado; a planilha conserva tags OCR, leituras originais associadas, unidades e coordenadas mesmo após a limpeza da imagem.

## 4.1.3 — correções da auditoria e revisão integrada

- Revisão aprovada e QA final bloqueantes; UID persistente e inventário schema 2.
- Cache de origem/OCR, fila, admissão raster/TIFF e CSV seguro.
- Três etapas; ZIP com PNG sem perdas, JPG de qualidade 100 e Tags.xlsx.
- Retirada completa da segmentação opcional, mantendo o runtime do OCR.
- Progresso OCR explícito, revisão contextual e limpeza gráfica localizada.
- Atalho na área de trabalho por padrão nas rotas MSI e Setup, com teste de reparo e desinstalação no CI.
- [Matriz A01–A21](docs/CORRECOES_AUDITORIA_4.1.3.md).

## 4.1.2 — Fluxo guiado e fidelidade da conversão

- Reconhece mantissas iniciadas por ponto/vírgula e unidades mmWC; confirma o campo inteiro quando o detector perde o zero inicial.
- Recupera indicadores M/MOS em células cinza junto à unidade e limpa o fundo sem apagar molduras, unidades ou limites.
- Revisa percentuais junto a válvulas com contexto geométrico e confirmação de leitura; a limpeza usa componentes limitados e conserva símbolos/tubulações vizinhos.
- Limpa triângulos, contornos antialias e ponteiros dinâmicos com fundo local, incluindo campos claros sobre canvas cinza.
- Preserva as cores de PSD/ESD/HIPPS em novas sessões. A neutralização explícita de sessões antigas continua independente da limpeza de status.
- Remove controles da faixa superior mantendo o título, que é centralizado por translação de pixels e incluído na geometria de inventário/revisão.
- Acrescenta QA por referência para bordas estáticas, resíduos e leituras pendentes; `--inspect` registra evidências e retorna erro se o QA falhar.
- Atualiza o pipeline para 14 e revalida análises antigas sem perder decisões manuais. Não acrescenta dependências.
- Introduz quatro etapas com pré-requisitos, confirmação de recortes, validação do lote, retomada, desfazer/refazer e histórico do ZIP efetivamente gerado.
- Fixa a saída em 3072 × 1806 px; mantém PNG padrão e JPG 95, com um único seletor de formato. Retira 16:9, bordas brancas e seletores de resolução.
- Corrige identidade de figuras DOCX, admissão de mídia ilegível, crop PDF rotacionado, cobertura OCR entre tiles, limites de tag e associações de inventário por ocorrência.
- Protege identificadores e contornos através do render final, uniformiza preenchimentos comprovados de bombas, recupera M/asteriscos e preserva a separação número/unidade.
- Simplifica os ajustes novos e identifica efeitos legados sem os desativar silenciosamente. A chave ONNX usa 95% fixos, com fallback independente do OCR.
- Prepara automaticamente o lote após confirmar recortes, prioriza a tela em foco e libera cada comparação pronta. Reaproveita OCR e segmentação compatíveis, acompanha a fila na validação e permite cancelar/retomar ou repetir falhas sem descartar telas concluídas.
- Retira apenas faixas externas comprovadamente vazias acima do título, compartilhando a geometria entre comparação, inventário e saída, sem deformar o sinótico.
- Veja a [matriz de implementação e validação](docs/FLUXO_E_FIDELIDADE_4.1.2.md) e as [correções visuais iniciais](docs/QUALIDADE_4.1.2.md).

## 4.1.1 — Correções da auditoria

- Corrige coordenadas PDF com rotação/CropBox, preservação de limites, contraste, composição alpha e limpeza sem restauração de números vizinhos.
- Isola a propriedade do cache de miniaturas e identifica origens por SHA-256 com cache de revisão baseado no sistema de arquivos.
- Torna troca de projeto/importação transacional, rejeita respostas de gerações anteriores e acompanha análises automáticas no estado de salvamento.
- Unifica limites de sessão/entrada, preserva proveniência do inventário e lê XLSX esparso sem materialização densa anterior à validação.
- Usa geometria final no foco/sincronização, calcula associações de tags sob demanda e cancela OCR entre tiles/lotes.
- Versiona a geração e validação de MSI/Setup no CI, com plataforma mínima compartilhada e teste real de instalação/desinstalação no runner.
- Aumenta a suíte Rust de 154 para 176 testes unitários, mantendo o teste de CLI; a suíte Python passa de 15 para 18 casos. Veja [correções e evidências](docs/CORRECOES_AUDITORIA_4.1.1.md).

## 4.1.0 — Interface neumórfica

- Introduz temas pérola e grafite, sombras opostas suaves, cartões elevados e seleções rebaixadas.
- Centraliza a decoração em componentes que preservam respostas, IDs, foco e interações nativas do egui.
- Separa os controles globais no cabeçalho e a navegação entre etapas, evitando sobreposição na janela mínima.
- Uniformiza sliders com trilho em gradiente, botão circular elevado e valor editável; amplia os controles pequenos de zoom.
- Mantém a geometria e os pixels das imagens, o título, a divisória e o arraste da comparação.
- Acrescenta regressões de teclado, controles desabilitados e contraste nos dois temas; atualiza a ajuda embutida e os manuais.
- Usa objetos de inicialização fornecidos pelo Rust no build GNU local, evitando mistura de CRTs com toolchains MinGW UCRT; o caminho MSVC do CI permanece inalterado.
- Não altera dependências nem os motores de processamento/OCR. O benchmark de desempenho da 4.0 continua registrado como histórico. Veja [validação 4.1](docs/VALIDACAO_4.1.md).

## 4.0.0 — Refatoração

- Remove assets de projeto e define contrato neutro para segmentação opcional.
- Adiciona gate de neutralidade para a árvore atual e o pacote.
- Preserva selos PSD/HIPPS/ESD e limites L/LL/H/HH por padrão, com neutralização explícita e registrada.
- Exporta ZIP somente com PNG/JPG, sem teto artificial de JPG, com cinco resoluções tipadas e placeholders opcionais.
- Separa inventários CSV/XLSX/JSON e compartilha as coordenadas finais entre revisão, exportação e QA.
- Unifica carga nativa, recorte, rotação e enquadramento; converte ICC para sRGB e respeita transformações de mídia DOCX.
- Preserva títulos longos por geometria quando o OCR não encontra a linha inteira e distingue baselines de texto/unidades de tubulações na remoção numérica.
- Remove super-resolução generativa e nitidez automática; aplica filtros opcionais em ordem definida e fundo uniforme por último.
- Consolida OCR multilíngue em PP-OCRv6 Tiny/Small com tiles nativos, confirmação em lote, texto PDF e deskew independente.
- Adiciona cache SHA-256, modo somente RAM, limpeza de cache, coalescência de prévias e caches limitados em memória.
- Separa os runtimes CPU e DirectML; mantém CPU como caminho padrão sem GPU dedicada adequada.
- Modulariza limpeza, geometria, estado de diagnóstico e serialização; centraliza tratamento de erros de tarefas.
- Amplia autoteste visual, testes de CLI/exportação e integridade do pacote; veja [Refatoração 4.0](docs/REFATORACAO_4.0.md).
- Validação local: 150 testes unitários comuns, CLI real, contrato ONNX sintético, 11 testes Python e 20 estados da interface aprovados. Auditorias de dependências/licenças passaram após atualizar os parsers e a biblioteca de fontes compatível.
- Benchmark final de três rodadas: mediana OCR de 41,663 s para 8,196 s (80,3% menor), com 43 tags e 21 valores correspondentes; PT-BR 13/13 no fixture neutro. Veja [método e limites](docs/VALIDACAO_4.0.md).
- Pacote portátil aprovado nos 15 checks do autoteste, verificação de DLLs e neutralidade, com resumos vinculados ao hash do executável e imagens de ajuda 4.0 embutidas.

## 3.1.1 — Auditoria de qualidade, consistência e recursos

- Validação concluída: 120 testes comuns, cinco testes locais de PDF e um contrato ONNX real aprovados, totalizando 126 testes Rust distintos; três testes Python de assets e 20 estados da interface também aprovados.
- CI Windows aprovado em provisionamento, formatação, Clippy, testes comuns, contrato ONNX, auditorias, empacotamento/aceitação e upload do pacote portátil da época. Os cinco testes com PDF permanecem locais, fora do CI público.
- Vincula OCR e decisões manuais à revisão do arquivo de origem; revalida sessões antigas e preserva a inclinação manual.
- Impede que caixas numéricas escapem da região revisada e mantém a prioridade de preservações manuais sobre remoções sobrepostas.
- Limpa a tinta de campos previstos pela segmentação sem repintar todo o fundo/borda; a proteção estática usa pixels após o denoise e não restaura resíduos já limpos.
- Unifica a leitura e a gravação de sessões entre interface e CLI, valida geometria/confiança e grava com buffer, sincronização e substituição atômica.
- Reutiliza os pixels e a textura original durante ajustes, evita uma imagem normalizada duplicada no recorte e cria a máscara de diagnóstico apenas quando solicitada.
- Limita o histórico por estimativa de memória e agrupa sliders por controle/gesto, incluindo a confiança ONNX.
- Amortiza a varredura do cache de miniaturas; o cache OCR deixa de ser invalidado pela versão de interface do app.
- Recarrega motores quando os modelos mudam e permite tentar novamente após falhas transitórias; expõe avisos de reconhecimento parcial.
- Dimensiona o lote de exportação por orçamento estimado de memória, preserva detalhes em imagens raster altas e não bloqueia máscaras numéricas inativas.
- Registra origem e aplicação real da segmentação no manifesto e amplia a cobertura de regressões. Veja [auditoria e evidências](docs/AUDITORIA_3.1.1.md).
- Revisão documental após a aprovação do CI: atualiza os oito documentos do app com versão, evidências e canais de download; preserva os textos legais e os registros das versões anteriores.

## 3.1.0 — Segmentação colaborativa ONNX v10

- Integrava um modelo local opcional ao mesmo ambiente ONNX Runtime do OCR. Seus pesos foram retirados da árvore atual na 4.0, que usa contrato neutro opcional.
- Processa tiles sobrepostos e reutiliza a segmentação durante ajustes de filtros.
- Adiciona proteção de tubulações, texto estático e símbolos e limpeza complementar de valores, badges e alarmes.
- Preserva o título, as decisões manuais e os controles globais de remoção.
- Oferece Automático, Forçar e Desativado, com confiança ajustável e indicação de disponibilidade.
- Valida os hashes do pacote local e o inclui na distribuição quando instalado.
- Mantém fallback heurístico e adiciona testes de contrato, reconstrução, proteção e compatibilidade de sessões.
- Executa a segmentação em CPU; os arquivos v10 estão versionados, mantendo a execução opcional no app.
- Revisão documental: alinha guia, manual e contrato ao comportamento implementado; registra limitações, distingue evidências locais do CI e identifica o pedido original como histórico.
- Preserva os bytes dos assets v10 no checkout Windows para evitar quebra de SHA-256 por conversão de quebras de linha do JSON.

## 3.0.4 — Desempenho do OCR

- Reaproveita confirmações independentes da página antes de repetir OCR em pequenos recortes.
- Descarta verificações caras de candidatos sem contexto de leitura, preservando os critérios de remoção.
- Otimiza os kernels de CPU do OCRS, preservando o tamanho de lote de reconhecimento Paddle.
- Limita os grupos de threads dos modelos leves e evita disputa de CPU entre os motores.
- Mantém um cache local de reconhecimento, invalidado por alterações na imagem, texto do PDF ou modelos.
- Reaplica as decisões manuais ao carregar o reconhecimento em cache.
- Executa o reconhecimento de seleções manuais em segundo plano.
- Registra tempos por etapa nas inspeções locais de qualidade.

## 3.0.3 — Comparação e preservação de detalhes

- Preserva o título do processo ao retirar as barras do sistema.
- Impede que os sliders expandam a coluna de ferramentas e elimina o espaço vazio até a área de imagens.
- Alinha original e normalizada no mesmo recorte e rotação, sem esticar as camadas.
- Corrige o arraste da divisória na imagem e mantém o comando visível durante zoom/navegação.
- Permite mover a comparação arrastando a imagem e preserva os controles de zoom na área de imagens.
- Redesenha os sliders com trilha espessa, degradê roxo/vermelho, botão circular e valores editáveis.
- Preserva linhas de sinal e contornos dos vasos na limpeza dos ponteiros de nível.
- Uniformiza o preenchimento de alertas em indicadores de fundo plano.
- Evita aplicar nitidez automática de ampliação em uma prévia que não foi ampliada e melhora a redução de texturas para preservar linhas finas.

## 3.0.2 — Qualidade da revisão e remoção automática

- Preserva a resolução da origem durante a limpeza da prévia, com carregamento até 4096 px.
- Executa OCR automaticamente na primeira revisão de cada página e aplica regiões e imagem na mesma revisão.
- Evita interpretar traços de válvulas como inteiros e gerar manchas claras a partir do fundo dos indicadores.
- Corrige a proteção de linhas para não preservar restos de dígitos alinhados a um rótulo.
- Atualiza a versão do pipeline: sessões anteriores refazem o OCR e preservam decisões manuais.
- Adiciona inspeção local de páginas reais para verificar o controle de remoção e registrar evidências.

## 3.0.1 — HMI Migration Tool

- Renomeia aplicativo, executáveis, pacotes, cabeçalho e manifestos.
- Atalhos consultam a versão atual do projeto; o atalho antigo encaminha ao novo.
- README/manual refletem o fluxo implementado de JPG/PNG e deixam de descrever SVG/aprovações não implementadas.
- Provisionamento de modelos com manifesto SHA256 versionado e autoteste offline real em `--self-test`.
- Corrige o CI Windows e verifica a aceitação do pacote portátil.
- Compila os fontes antes de gerar o ZIP para evitar executável desatualizado.
- Cache isolável por variável de ambiente e importação das preferências anteriores.

## 3.0.0

- Aprimora limpeza numérica/Experion, OCR duplo, recorte, filtros, ajuda e inventários JPG/PNG.
- A descrição anterior mencionava reconstrução SVG e aprovações formais que não integravam o executável distribuído. A documentação foi corrigida em 3.0.1.

## 2.5.0

- Modo Comparação com deslizador restaurado como alternativa aos dois painéis na revisão; zoom e edição de caixas no lado original, com coordenadas relativas ao recorte.
- Lista de telas selecionáveis na exportação, seleção de todas/nenhuma e botão que informa quantas telas serão processadas no mesmo ZIP.
- Resultado informa telas solicitadas, exportadas e não exportadas, distinguindo exportação completa e parcial.
- Exportação acessível por botão fixo no rodapé; resumo com rolagem para janelas pequenas e relatórios extensos.
- Corrigido descarte da tela no modo JPG + PNG quando apenas o JPG excede 2 MB; o PNG agora é preservado, com aviso.
- Teste de lote pelo worker da interface: importação mista, seleção parcial, falha isolada e preservação do PNG com JPG grande.
- Limpeza da pasta de trabalho: fontes, executáveis, ambiente Python e artefatos do HMI Migration Studio antigo removidos; projeto Rust e seu cache de desenvolvimento preservados.

## 2.4.0

- Comparação em dois painéis independentes: original completo e imagem normalizada completa, preservando proporções.
- Zoom independente por botões e Ctrl + roda, navegação por barras/arraste na normalizada, botão Ajustar e janela ampliada.
- Seleção de valores numéricos na etapa Delimitar display: OCR do lote, seleção individual, Selecionar todos e Nenhum.
- Valores marcados são removidos; desmarcados são protegidos de máscaras sobrepostas e permanecem visíveis na normalização/exportação.
- Decisões manuais persistem na sessão e são preservadas ao repetir OCR ou alterar o recorte.
- Marcação manual de valores/áreas protegidas na etapa anterior e traduções Português-BR / English-US atualizadas.
- Testes de seleção, compatibilidade de sessões, persistência após OCR/recorte e ajuste integral em diferentes proporções.

## 2.3.0

- Interface Português-BR / English-US com troca imediata, incluindo controles, mensagens de andamento e avisos.
- Temas claro e escuro aplicados à grade, prévia, painéis, diálogos e tabelas.
- Preferências de idioma/tema persistidas separadamente das sessões de documentos.
- Popup em toda inicialização com ícone, nome, versão, desenvolvedor, bibliotecas e botão Fechar; reabertura por Sobre.
- Ícone vetorial original com PNG e ICO de múltiplas resoluções, integrado à janela e ao executável portátil.
- Validação de traduções, persistência e temas; comando de captura automatizada da interface sem alterar preferências pessoais.

## 2.2.0

- Bibliotecas open source imageproc 0.27.0 e fast_image_resize 6.1.0 incorporadas ao motor local.
- Filtro bilateral em lugar de mediana, preservando tubulações de um pixel.
- Transferência de fundo que preserva traços/rótulos cinza de baixo contraste.
- Rotação bicúbica, Lanczos3 com SIMD e nitidez por luminância com limite de halos e ajuste de detalhe.
- Renderização PDF de exportação até 600 DPI/36 MP; cache da grade permanece inalterado.
- JPG de qualidade 95 por padrão; novos modos PNG sem perdas e JPG + PNG, com perfil ICC sRGB.
- Compatibilidade de sessões 2.1.x com os novos parâmetros e testes de preservação de linhas, cores e pixels PNG.

## 2.1.1

- PDFium carregado uma vez por processo e reutilização de até dois documentos abertos.
- Cache persistente de miniaturas, limitado a 256 MiB e invalidado quando a origem muda.
- Pedidos da área visível substituem trabalhos antigos de rolagem; pré-carregamento de linhas adjacentes.
- Proteção das texturas visíveis e reutilização da imagem original nas alterações da prévia.
- Remoção da geração de prévias de alta resolução na grade de seleção.
- Correção do agendamento que podia repintar continuamente enquanto uma prévia estava pendente.
- Aviso específico para arquivo PDFium em uso (erro Windows 32), agrupamento de avisos e nova tentativa de miniaturas.
- Empacotamento por versão, preservando os binários de aplicativos abertos e evitando cópia de DLL idêntica.
- Testes de cache, invalidação, corrupção, limite em disco, fila de navegação e reutilização após mais de 40 páginas.
- Comando de benchmark PDF com verificação de zero renderizações adicionais no retorno.

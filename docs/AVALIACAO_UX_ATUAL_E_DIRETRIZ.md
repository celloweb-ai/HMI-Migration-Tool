# Avaliação da UX atual e direção recomendada

Consulta e inspeção iniciadas em 21/12/2026 UTC. Base: checkout local de `fix/trip-indicator-neutralization`, inspeção de código e capturas nativas do candidato local em português/inglês e temas claro/escuro. A conferência final da rodada 15 concluiu 23 capturas, sem erros e sem gravar preferências, após corrigir um defeito que ocultava o corpo da aplicação. Revisão, editor, exportação e janela mínima foram conferidos visualmente. As capturas usam a demonstração neutra, não documentos de cliente. A distribuição publicada 4.1.5 pode apresentar controles já retirados neste checkout.

## Parecer

A UX tem uma estrutura adequada, mas ainda não é uma referência de acabamento profissional. Também não existe evidência que permita classificá-la como a mais profissional disponível. As prioridades são confiabilidade da conversão, consistência dos estados e revisão simples; em seguida, hierarquia visual e aproveitamento da área de trabalho.

Recomendo uma interface de ferramenta técnica para Windows: superfícies discretas, comandos com hierarquia clara, imagem como conteúdo principal, detalhes sob demanda e uma ação principal por etapa. O fluxo **Selecionar telas → Delimitar → Revisar → Exportar** deve permanecer.

O app prepara um fundo e um inventário; ele não é a IHM que opera o processo. A saída monocromática e o estado inativo são requisitos deste projeto. Não são uma exigência universal de que uma IHM operacional jamais use cores. As sobreposições dinâmicas no destino têm outra responsabilidade.

## Referências atuais

A [série ISA-101](https://www.isa.org/standards/isa-101-series-of-standards) enfatiza filosofia consistente, fatores humanos, usabilidade, navegação, desempenho e validação durante o ciclo de vida. As páginas públicas foram usadas como orientação; esta avaliação não corresponde a uma auditoria integral ou certificação das normas.

O material de [IHM de alto desempenho da Inductive Automation](https://inductiveautomation.com/resources/article/design-like-a-pro-optimizing-your-hMI) enfatiza informação em contexto, prioridades e navegação. A apresentação de [exemplos específicos por indústria, atualizada em 2026](https://inductiveautomation.com/resources/webinar/design-like-a-pro-exceptional-industryspecific-hmis), também reforça que o uso deve orientar a tela. A aparência de novidade não substitui a tarefa do operador.

Para a interface Windows, a [Microsoft](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/layering) recomenda profundidade e sombras com propósito, observando que seu excesso cria ruído visual. O [Fluent 2](https://fluent2.microsoft.design/layout) relaciona espaçamento, grupos e responsividade à hierarquia da informação. Essas diretrizes fundamentam a proposta abaixo; não exigem trocar a tecnologia Rust/egui.

## O que manter

- Quatro etapas com avanço explícito, retorno e preservação do trabalho.
- Preparação automática após o recorte, prioridade da tela em foco e primeira comparação liberada antes do fim do lote.
- Dois painéis e comparação como alternativa; zoom e navegação devem conservar o contexto observado.
- Pendências restritas à tela atual e intervenções excepcionais reversíveis.
- Saída fixa e um ZIP com PNG, JPG e `Tags.xlsx`, sem escolhas redundantes de resolução ou qualidade.
- Ajuda integrada, idiomas, temas e processamento local.

## Melhorias identificadas na base inspecionada

| Prioridade | Observação no candidato | Direção recomendada |
| --- | --- | --- |
| P0 | Resíduos, símbolos inconsistentes e bloqueios foram corrigidos e reavaliados na amostra ativa: dez telas e cinco referências adicionais passaram pelo QA e pela exportação. A exclusão da página FUTURE permanece registrada separadamente. | Manter o aceite de fidelidade e a revisão de documentos novos. Explicar o bloqueio pela tela e pelo objeto; o operador não deve diagnosticar máscaras, inferência ou contagens internas. O aceite da amostra não mede preferência dos operadores nem certifica todos os documentos. |
| P1 | Botões, cartões, seletores e painéis usam sombras claras/escuras e contornos em grande parte da interface. | Reduzir o relevo permanente. Destacar principalmente o comando de avanço, a etapa atual e a exceção selecionada; reservar maior elevação para menus e diálogos. |
| P1 | Na revisão sem pendências, a lateral ainda exibe os dois botões de navegação desabilitados, filtros e uma mensagem de ausência de bloqueios. | Oferecer um estado vazio compacto. Recolher a navegação de exceções quando não houver itens e permitir reduzir a lateral, preservando a navegação entre telas. |
| P1 | A lateral ocupa cerca de 315 px: aproximadamente 23% da janela de 1360 px e 28% da janela mínima de 1120 px inspecionadas. A imagem também tem faixas livres devido às proporções. | Priorizar a área de imagem e permitir recolhimento contextual. Não esticar o sinótico para preencher o espaço; conservar a geometria e comparar o mesmo trecho. |
| P1 | Uma captura mostra “Revisão do lote aprovada” junto do botão “Validar e continuar”. | Quando a revisão vigente já estiver aprovada, usar “Continuar para exportação”. Manter a revalidação interna de identidade e configuração sem sugerir que o operador precisa repetir uma decisão. |
| P1 | Origem e saída podem apresentar percentuais de zoom diferentes porque suas resoluções e enquadramentos são diferentes. | Comunicar “Ajustado” quando pertinente e validar alinhamento do conteúdo. Avaliar o recorte como origem principal da revisão, com acesso à página completa para contexto. Não interpretar percentuais diferentes, isoladamente, como defeito de sincronização. |
| P2 | A ajuda contextual comum é disparada por hover; existe ajuda geral por F1 e foco visível em controles. | Conferir ajuda contextual por teclado, tamanho de alvos, posicionamento em telas menores e contraste dos estados de foco/seleção. Evitar informação essencial disponível apenas em tooltip. |
| P2 | O manifesto desliga as funcionalidades padrão do eframe e seleciona fontes/glow; a árvore efetiva não habilita AccessKit. | Avaliar a integração com a acessibilidade do Windows e testar Narrador e navegação por teclado. Capturas e metadados de widgets não comprovam atendimento por tecnologia assistiva. |
| P2 | OCR e pendência selecionada usam animação para chamar atenção. | Conservar texto e progresso contínuos, com pulsação suave e opção de reduzir movimento. Reservar os estados de erro para uma falha efetiva; a sinalização de trabalho em andamento precisa ser inequívoca. |

## Implementação da interação guiada

A orientação abaixo das quatro etapas acompanha o estado atual e explica a próxima ação. A preparação continua automática depois de Confirmar recortes. O comando de avanço abre diretamente uma pendência já conhecida, acompanha a análise em andamento e usa Continuar para exportação quando a revisão vigente está aprovada.

Na lateral, Pendências desta tela vem antes da navegação. Anterior, contador e Próxima aparecem somente quando há múltiplas ocorrências. A tela sem pendências oferece uma instrução curta para conferir a imagem e continuar. A lista completa deixou de competir com a fila obrigatória: Ver elementos detectados é uma consulta secundária, com retorno explícito. O editor conserva as correções em rascunho e a proteção contra perder mudanças ao navegar.

A ação que depende do operador recebe um contorno pulsante, sem apagar seu texto. O destaque muda para o item da fila, a confirmação da ocorrência ou o avanço, conforme o contexto. Reduzir movimento, em Preferências, mantém estáticos os destaques de ação, OCR e ocorrência. A pulsação usa um ciclo de 1,6 segundo; o progresso do OCR continua representando trabalho real, sem círculo animado.

O relevo duplo foi removido de botões e cartões comuns. Contornos de foco e a seleção continuam visíveis; a elevação fica nos menus e diálogos. A lateral pode ser recolhida para ampliar as imagens, sem distorcer o sinótico, e reabre automaticamente ao focar uma pendência. A ajuda nas interrogações responde a clique e Tab; Esc fecha primeiro a explicação, preservando o contexto de edição.

A exportação tem largura máxima de 1120 px, cartões com alturas consistentes, empilhamento em janela estreita e resumo com rolagem própria. A única ação Exportar ZIP fica no rodapé persistente. O cabeçalho usa a altura natural dos controles, preservando o corpo da aplicação. A composição foi verificada nas quatro etapas, dois idiomas, dois temas e duas dimensões de janela, além das capturas nativas. O ZIP conserva PNG sem perdas, JPG de qualidade 100 e Tags.xlsx. Nenhuma ferramenta de desenho removida foi reintroduzida e as mudanças não acrescentam escolhas rotineiras de conversão.

Esses comportamentos estão implementados no checkout e passam por regressões de fluxo, foco, ajuda e layout. O aceite atualizado e as limitações de ambiente constam em [correções e validação](CORRECOES_REVISAO_E_FIDELIDADE.md). A pesquisa não comprova preferência dos operadores; essa medição continua dependendo das tarefas de uso descritas a seguir.

A verificação de recursos usou `cargo tree -p eframe -e features --locked`, sem alterar dependências. O [manifesto do eframe 0.33.3](https://github.com/emilk/egui/blob/0.33.3/crates/eframe/Cargo.toml) documenta AccessKit como ponte para as APIs de acessibilidade da plataforma. Também convém incluir o editor de exceções nos ensaios de janela mínima e escala de DPI e revisar singular/plural em mensagens como a quantidade de telas.

## Contraste: medição, não impressão visual

Foram calculadas razões de contraste sRGB a partir das cores sólidas de `src/preferences.rs`, contra a superfície principal. Os valores abaixo são arredondados para apresentação; não medem todos os controles, transparências ou pixels antialiasados.

| Elemento | Tema claro | Tema escuro |
| --- | ---: | ---: |
| Texto principal | 10,34:1 | 11,79:1 |
| Texto secundário | 5,66:1 | 7,14:1 |
| Acento principal | 5,92:1 | 8,30:1 |
| Borda comum, cor sólida | 1,52:1 | 1,86:1 |
| Contorno ativo, cor sólida | 3,23:1 | 4,51:1 |

O texto base apresenta bom contraste nessa amostra. As bordas comuns são suaves; isso não reprova automaticamente um botão identificável pelo texto. Uma borda que seja o único sinal necessário de estado exige avaliação própria, incluindo a transparência efetiva. As referências são [contraste de texto](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html), [contraste não textual](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html), [foco visível](https://www.w3.org/WAI/WCAG22/Understanding/focus-visible.html) e [alvos de interação](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html). WCAG é usada aqui como referência de avaliação, sem declaração de conformidade integral do app desktop.

## Como comprovar a melhoria

Comparar a UX atual com a proposta usando as mesmas origens e o mesmo hardware. As tarefas devem incluir lote limpo, recorte incorreto, reconhecimento duvidoso, retomada, cancelamento e exportação. Medir tempo até a primeira comparação, ações necessárias, retornos, erros, decisões manuais, exportações refeitas e compreensão do estado atual.

As exigências de resultado continuam objetivas: unidades e contornos preservados; números autorizados retirados; estados inativos uniformes; tags corretos no Excel; PNG equivalente à prévia; retomada sem processamento duplicado. Testes de interface automatizados e capturas não substituem esse ensaio com usuários representativos.

Ver também a [comparação com projetos públicos e prioridades de engenharia](REFERENCIAS_MERCADO_E_MELHORIAS.md).

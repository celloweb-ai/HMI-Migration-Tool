# Refinamento de UX sobre o pipeline 33

Escopo: tornar a interface mais sóbria e a revisão mais direta, preservando a sequência **Selecionar telas → Delimitar → Revisar → Exportar** e a área de visualização. Esta revisão não altera OCR, modelo ONNX, limpeza, unidades, contornos ou o contrato de exportação.

## Auditoria das funções

| Função | Necessidade e decisão | Interface e código |
|---|---|---|
| Importação pela tela inicial e pelo menu Arquivo | Manter. O primeiro acesso orienta o início; o menu continua disponível nas outras etapas. | Duas entradas para a mesma operação, sem duplicar o processamento. |
| Seleção de páginas e recorte do display | Essencial. Manter detecção, sugestão de figura e ajuste manual, pois atendem origens distintas. | Precisão numérica e inclinação já são contextuais. Sem alteração nesta rodada. |
| OCR automático, progresso, cancelar e retomar | Essencial para PDFs extensos e recuperação de problemas. | Mantidos. Nenhuma nova configuração de OCR ou política de limpeza. |
| Dois painéis, comparação, divisória e zoom | Essencial e já aprovado pelo usuário. | Arquivos de canvas e visualizador preservados. Não alterar margens, tipografia global ou resolução da janela. |
| Fila de pendências desta tela, anterior/próxima e destaque | Essencial para localizar exceções. | Mantida a navegação local. Informações das outras telas permanecem distintas. |
| Aceitar análise e Remover | Essenciais, com sentidos diferentes. | Confirmação recebe destaque visual. A transação, os guards, a invalidação e o recálculo continuam nos mesmos métodos. |
| Remover resíduo e confirmar componente estático | Manter. Evitam apagar por suposição um elemento legítimo ou um componente sem prova de localização. | Permanecem contextuais ao achado de pixels. |
| Correção de texto | Manter. OCR incompleto e divergente exige uma saída localizada. | Texto continua acessível, inclusive por teclado. Nenhuma edição é salva implicitamente. |
| Classificação | Útil para exceções, desnecessária como decisão obrigatória em cada item. | Tipo reconhecido fica visível; o seletor começa recolhido em **Corrigir classificação**. A função continua no código. |
| Separar valor e unidade | Essencial quando ambos compartilham uma região. | Só aparece quando aplicável. Não se mantém um botão desabilitado para uma leitura simples. A separação segura continua obrigatória. |
| OCR de uma região existente | Útil apenas para leitura vazia sem limites numéricos confirmados. | Exibido nesse contexto. A implementação e a proteção contra respostas atrasadas são mantidas. |
| Vínculos Tag/Unidade e papel PV/SP | Úteis para corrigir o inventário, mas opcionais para a operação normal. | Começam recolhidos. Abrir a seção não altera dados; editar um vínculo continua criando rascunho e exigindo confirmação. |
| Todos os elementos detectados | Consulta avançada útil para conferir omissões e itens tratados. | Mantida como acesso secundário. Não substitui a fila de exceções. |
| Aparência e resolução do lote | Necessárias para origens degradadas e destinos com dimensões diferentes. | Mantidas no painel contextual, com prévia, aplicar e descartar. Não foram promovidas ao fluxo principal. |
| Regras da estação | Ajuste especializado. | Permanecem em Ajuda, com edição contextual. Nenhuma regra ou proteção é retirada. |
| O que é preservado e Diagnóstico | Informações de apoio, sem ação obrigatória. | Permanecem em Ajuda. Não se recria o menu genérico Mais na revisão. |
| Tags.xlsx | Entrega obrigatória. | Sempre incluída no ZIP, sem novo seletor. Os vínculos opcionais não autorizam remover pixels. |
| Importar/exportar inventário CSV, XLSX e JSON | Útil para integração e correções especializadas; diferente de Tags.xlsx. | Mantido em Arquivo → Inventário. Não deve gerar decisões extras na exportação normal. |
| PNG/JPG/XLSX na exportação | Necessários para informar o conteúdo do pacote. | Cartões mais discretos; removidos somente os ícones de ajuda que repetiam o texto já exibido. O conteúdo permanece visível. |
| Avisos de exportação | Necessários e não bloqueadores. | Quantidade permanece visível; detalhes ficam recolhidos quando a exportação terminou sem falhas. Falhas abrem os detalhes. |
| Preferências dentro de Sobre | Redundantes e incoerentes com uma tela informativa. | Removidos de Sobre; idioma, tema e armazenamento continuam no menu Preferências. Foi retirado do código o ramo compacto sem chamadores, não o mecanismo de preferências ou cache. |
| Desfazer, refazer, sessão e recuperação | Essenciais para revisão segura e trabalho prolongado. | Mantidos, sem alterar persistência ou o controle de rascunhos. |

## Hierarquia visual

- Os passos conservam seus rótulos e medidas. A etapa ativa recebe a superfície de destaque; as demais usam uma apresentação mais discreta, com foco de teclado e resposta ao hover.
- O cabeçalho da revisão mantém identificação, preparação e avisos. O nome completo fica disponível ao passar o mouse; sua linha não força uma expansão do painel.
- **Sem avisos automáticos** descreve o resultado do QA sem sugerir que todo o OCR ou a imagem estejam certificados. **Pacote pronto para exportação** informa a elegibilidade da operação.
- No editor, o tratamento previsto precede as opções especializadas. A ação de confirmação tem prioridade visual; a edição permanece transitória até a confirmação.
- Não há alteração de paleta, fonte, espaçamento global ou ferramentas da área dos sinóticos.

## Limites da entrega

A execução Windows das 45 telas é a linha de base recebida, não uma medição deste refinamento: 45 imagens idênticas às evidências de origem, 18 aprovações de QA de imagem e 27 avisos; os resíduos conhecidos continuam em revisão. O refinamento de UX não elimina essas pendências de conversão.

A correção coordenada da fila entre preparação, inventário e validação é uma alteração funcional separada, em `app_preparation.rs` e `App::receive`. Deve ser identificada separadamente dos ajustes visuais na evidência de testes.

Os resultados efetivamente executados e a comparação geométrica das capturas serão registrados em `evidence/ux33`. Não atribuir ao novo diff os testes da compilação anterior.

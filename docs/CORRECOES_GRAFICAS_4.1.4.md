# Correções gráficas e seleção — 4.1.4

A versão 4.1.4 acrescenta estas correções à base 4.1.3. Os pacotes são versionados, preservando as distribuições anteriores.

## Comportamento

| Área | Correção |
| --- | --- |
| Alertas junto a válvulas | Remove o quadrado vermelho com marca central e moldura comprovadas; preserva válvula, tubulação, identificadores e regiões mantidas. |
| Estados R/U/T/O | Desenha quatro quadrados vazados, com letras e contornos cinza e interior igual ao canvas. Detecta espaçamentos entre células e distingue O de leituras OCR L/0. |
| Nível | Retira o ponteiro achatado na base e seu traço separado, conservando trilhos, tampas, graduações e paredes do vaso. |
| Preenchimento de válvulas | Neutraliza superfícies cinza fechadas comprovadas por pares de triângulos; conserva contornos e tubulações. |
| Totalizadores | Completa franjas conectadas a leituras já apagadas em campos claros. Corrige a separação por tinta quando a confirmação do valor sobrepõe o começo da unidade. |
| Qualidade BAD | Qualifica o status isolado junto a um campo de leitura; não promove prosa contendo BAD a uma remoção automática. |
| MOS e alarmes | A lista **MOS e alarmes (opcional)** oferece seleção por ocorrência: marcar retira; desmarcar mantém. **Localizar** destaca o elemento. **Aplicar a vários itens** confirma grupo, ação e alcance; há persistência e desfazer/refazer. |
| Contornos da revisão | A original recebe os destaques; a normalizada mostra somente os pixels de saída, inclusive durante a interação. |

A escolha explícita por ocorrência vale mesmo com a limpeza geral de status desligada. A prévia e a exportação usam a mesma política. Unidades L (litros) e h (horas) permanecem separadas de limites L/LL/H/HH; ESD/PSD/HIPPS não são apagados. A neutralização de cor segue a política de selos existente. Manter e Proteger continuam prioritários.

Letras de alarme podem ter caixas OCR recortadas. Sua recuperação usa componentes pequenos e limitados; uma linha de processo ligada ao componente não é apagada automaticamente. A análise não é infalível: quando faltar uma detecção, a revisão manual de regiões continua disponível.

O reconhecimento tem identidade v10, para revalidar classificações e geometrias antigas sem descartar decisões manuais compatíveis. MSUO exige prova local concordante e moldura da fonte; a limpeza da moldura completa não usa o padding de uma caixa de texto. Provas estáticas da fonte protegem linhas nos demais subpasses. O QA do título distingue branco de ícones azuis sem retocar o antialiasing. O pipeline interno passa a 16 na [revisão final de interface e proteção](REVISAO_FINAL_4.1.4.md). Não há novos modelos ou dependências. A [auditoria de ruídos](AUDITORIA_RUIDOS_4.1.4.md) detalha as novas correções de proteção, tinta fraca e geometrias incompletas.

## Validação

- 322 testes Rust, 1 teste CLI e 17 testes Python passaram. Os 14 testes ignorados na execução padrão não são contados como aprovados.
- Preparação com OCR real executada separadamente, incluindo reaproveitamento e equivalência da prévia com o PNG exportado.
- Formatação, Clippy com `-D warnings` e verificação de neutralidade aprovados.
- Pacote portátil compilado dos fontes e aprovado pelo `--self-test`, incluindo OCR, PNG/JPG, Excel, geometria e fidelidade.
- Cinco referências documentais locais passaram no QA final: zero regiões residuais detectadas e zero danos nas bordas estáticas ou regiões protegidas verificadas. A conferência independente passou em 48 verificações de pixels, incluindo unidades, selos, MSUO, o quadro vizinho e a linha tracejada antes atingida pela remoção do horário.
- Seis migrações de decisões Manter/Pendente passaram com QA aprovado, UID e pixels preservados: leitura recuperada, modo M* e MSUO. A limpeza da moldura não foi bloqueada pelas regiões internas mantidas.
- 20 cenários de interface concluídos sem erros nem gravação de preferências; integridade do ZIP e scripts de desbloqueio conferidos.

Os documentos de referência e as imagens privadas não integram o repositório. GPU/DirectML, outras máquinas e documentos não examinados não foram certificados por esses ensaios. O CI remoto mantém seus próprios checks, incluindo segurança de dependências, portátil e instaladores; a validação local não substitui esse resultado.

# Revisão final de interface e proteção — 4.1.4

Complemento à [auditoria de ruídos](AUDITORIA_RUIDOS_4.1.4.md), antes da publicação. O fluxo permanece em três etapas, com PNG sem perdas, JPG de qualidade 100 e Tags.xlsx no mesmo ZIP.

## Operação da revisão

**Revisar pendências** apresenta a contagem da tela atual, uma lista e as ações **Manter**, **Retirar** e **Próxima pendência**. **Todos os elementos** permite conferir decisões anteriores. A associação entre tag, leitura e unidade fica em **Corrigir região e associação**.

**MOS e alarmes (opcional)** conserva a seleção por ocorrência. **Aplicar a vários itens** reúne grupo, ação e alcance, mostra a proposta e exige confirmação. Itens duvidosos e decisões manuais de preservação não são removidos em lote. **Mais opções de revisão** reúne navegação entre telas e seleção por retângulo. Desfazer continua disponível.

A seleção é destacada na original. A normalizada permanece sem caixas de interação, inclusive durante o hover. A comparação tem uma única divisória dentro da imagem. O zoom sincronizado usa a geometria real do recorte e mantém Ajustar responsivo ao tamanho da janela. Os percentuais podem diferir entre imagens de dimensões distintas.

## Contraponto independente

Dois auditores examinaram texto e símbolos; um terceiro conferiu os achados e a interação. A revisão inicial dos novos patches identificou estas causas, cobertas pelas correções e regressões:

| Prioridade | Causa | Correção e controle |
| --- | --- | --- |
| P1 | Próxima pendência podia selecionar uma região de outra tela sem trocar o foco real. | Troca a tela, descarta a geometria antiga, encerra o painel antigo no mesmo clique e retoma o enquadramento quando a prévia chega. |
| P1 | A franja de percentual podia atingir unidade automática que cruzava a caixa OCR. | Unidades preservadas participam da captura e da guarda de pixels, mesmo sem decisão manual. |
| P1 | A pintura principal podia ignorar pontos estruturais comprovados pela fonte. | Guarda nos dois passes, incluindo antialias; teste usa pontos estáticos não vazios. |
| P2 | Ajustar, ativação da sincronização e redimensionamento podiam deixar ampliações independentes. | Inicialização separada de Ajustar e sinalização de mudança do fit; testes acionam os controles reais nos dois painéis. |
| P2 | Manter não tinha efeito para rótulos pendentes e outros tipos protegidos. | Preservação explícita para qualquer tipo; retirada continua restrita aos tipos permitidos. |
| P2 | PSD cinza podia manter letras claras ou transformar só o interior da caixa OCR. | Letras pretas sobre cinza claro e franjas do mesmo selo comprovado, preservando moldura, vizinhos e Manter. |
| P2 | Um contorno cinza vazado podia ser confundido com metade preenchida de válvula. | Exige interior preenchido, contorno próprio mais escuro e contorno espelhado da metade já vazada. |
| P2 | OCR duplicado de um botão podia simular dois botões de navegação. | Exige dois frames físicos separados; duplicatas não satisfazem o par. |
| P2 | Caixa OCR de 1–2 px podia produzir core invertido na busca do bisel. | Valida os limites na entrada e antes do inset; controles mínimos não alteram a imagem nem causam panic. |
| P2 | QA podia contar o próprio fundo cinza médio como tinta numérica residual. | O limiar considera o fundo local capturado; controles distinguem campo vazio, número forte e leitura fraca. |

O reconhecimento permanece em **v10**; o pipeline passa a **16** para revalidar saídas anteriores, reaplicando decisões manuais compatíveis. Não há novas dependências ou modelo de segmentação. A busca de frames é dispensada quando falta contexto de módulo.

## Verificação e distribuição

As regressões dirigidas abrangem casos positivos, OCR recortado, duplicatas, caixas mínimas, estruturas e unidades preservadas, desfazer e interação real. A suíte completa e os checks de fmt, Clippy, Python, OCR real, audit e deny continuam no CI Windows.

As notas da distribuição identificam o commit e o CI que produziram ZIP portátil, MSI e Setup EXE. A aceitação dos pacotes inclui integridade, autoteste e instalação em máquina descartável. Amostras reais e evidências locais permanecem fora do Git. GPU/DirectML e uso com operadores não são certificados por estes testes.

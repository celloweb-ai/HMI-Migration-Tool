# Sessões e inventários do pipeline 36

- `session.example.pivision` mostra uma sessão de versão **36** sem OCR persistido, com limpeza automática e perfil 3072 × 1806. O aplicativo preserva unidades e limites fixos. Só retira alarmes ativos quando há evidência. Ajuste o caminho da origem.
- `preferences.example.json` apresenta as preferências de idioma, tema e uso de cache somente em memória.
- `tag_map.example.csv`: estrutura do inventário de revisão; o hash de exemplo não corresponde a uma origem real.

## Normalização e inventário

A normalização aplica regras gerais à imagem e ao texto reconhecido. Ela funciona sem inventário e sem referências específicas de cada página. Uma lista externa de ocorrências esperadas serve apenas para aferir a cobertura depois da análise.

Exporte o inventário atual em CSV/XLSX/JSON antes de editá-lo. O schema **2** usa `region_uid` persistente e `region_revision` para rejeitar edições desatualizadas, mesmo com caixas iguais ou índices reordenados. Preserve identificadores, `source_*`, assinatura da origem e `geometry`. Nunca reaproveite uma linha de uma região excluída. Inventários schema 1 podem ser lidos, mas precisam ser reexportados antes de aplicar edições.

Você pode editar as coordenadas finais normalizadas ou em pixels. Se ambas mudarem, precisam concordar. A inversão de geometria preserva dimensões numa translação mesmo com rotação. Correções de análise seguem as validações de revisão. Unidades e identificadores estáticos não podem ser reclassificados para retirada. Os campos de decisão obedecem à política automática. As colunas `unit`, `value` e `policy_action` são **somente para consulta**. Para corrigir associações, use **Vínculos do inventário** no editor da leitura. Uma linha inválida ou um conflito de revisão em uma tela com correções rejeita toda a importação. A preparação concluída nas demais telas é preservada.

CSV protege prefixos de fórmula com apóstrofo e marca `text_encoding=hmi-apostrophe-v1`. A reimportação retira somente o escape identificado por essa marca, preservando apóstrofos e texto original. XLSX usa células de texto; JSON conserva strings. Não remova a coluna de codificação antes de reimportar.

O ZIP principal inclui `Tags.xlsx` com as ocorrências das telas exportadas, as coordenadas finais e os nomes das imagens. Se você omitir a cópia JPG, essa coluna fica vazia. Use essa planilha para montar as sobreposições e exporte o inventário separadamente para editar regiões.

O fluxo segue **Selecionar telas → Delimitar → Revisar → Exportar**. O aplicativo revalida as análises incompatíveis de sessões antigas e preserva as unidades. O modelo v12 de preenchimentos é incorporado e automático. Resultados compatíveis de OCR podem ser reutilizados. Os modelos de reconhecimento continuam necessários.

## Compatibilidade das sessões

Sessões novas usam a versão interna 36 e exigem um aplicativo
que a aceite. A leitura de sessões anteriores é preservada, com revalidação das
análises e conservação das regiões manuais compatíveis. Rascunhos do editor e
da aparência não integram o arquivo salvo; a confirmação resolve a edição antes
de salvar. Consulte o [registro da revisão UX](../docs/UX_TELA3_REV02_IMPLEMENTACAO.md).

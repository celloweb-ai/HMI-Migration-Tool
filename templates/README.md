# Sessões e inventários — 4.1.8

- `session.example.pivision` mostra uma sessão de versão **34** sem OCR persistido, com limpeza automática e perfil 3072 × 1806. O aplicativo preserva unidades e limites fixos. Só retira alarmes ativos quando há evidência. Ajuste o caminho da origem.
- `preferences.example.json`: idioma e tema.
- `tag_map.example.csv`: estrutura do inventário de revisão; o hash de exemplo não corresponde a uma origem real.

Exporte o inventário atual em CSV/XLSX/JSON antes de editá-lo. O schema **2** usa `region_uid` persistente e `region_revision` para rejeitar edições desatualizadas, mesmo com caixas iguais ou índices reordenados. Preserve identificadores, `source_*`, assinatura da origem e `geometry`. Nunca reaproveite uma linha de uma região excluída. Inventários schema 1 podem ser lidos, mas precisam ser reexportados antes de aplicar edições.

Coordenadas finais normalizadas ou em pixels podem ser editadas; se ambas mudarem, precisam concordar. A inversão de geometria preserva dimensões numa translação mesmo com rotação. Correções de análise seguem as validações de revisão. Unidades e identificadores estáticos não podem ser reclassificados para retirada; campos de decisão obedecem à política automática. `unit`, `value` e `policy_action` são **derivados e somente para consulta**; para corrigir associações, use Associação para o inventário no editor da ocorrência. A aplicação é transacional: uma linha inválida rejeita o arquivo inteiro.

CSV protege prefixos de fórmula com apóstrofo e marca `text_encoding=hmi-apostrophe-v1`. A reimportação retira somente o escape identificado por essa marca, preservando apóstrofos e texto original. XLSX usa células de texto; JSON conserva strings. Não remova a coluna de codificação antes de reimportar.

O ZIP principal gera automaticamente `Tags.xlsx`, com as ocorrências das telas efetivamente exportadas, coordenadas finais e referências PNG/JPG. Essa planilha é uma entrega para montagem das sobreposições, não o inventário de edição de regiões.

O fluxo atual tem quatro etapas: Selecionar → Delimitar → Revisar → Exportar. Sessões antigas revalidam análises incompatíveis e migram decisões conflitantes para a política automática; unidades permanecem sempre mantidas. Preferências da antiga segmentação opcional são ignoradas. O modelo v12 de preenchimentos é incorporado e automático; sua identidade revalida a revisão visual sem exigir novo OCR compatível. Os modelos ONNX usados pelo OCR continuam necessários.

Sessões salvas por esta branch usam a versão interna 34 e exigem um aplicativo
que a aceite. A leitura de sessões anteriores é preservada, com revalidação das
análises e conservação das regiões manuais compatíveis. Rascunhos do editor e
da aparência não integram o arquivo salvo; a confirmação resolve a edição antes
de salvar. Consulte o [registro da revisão UX](../docs/UX_TELA3_REV02_IMPLEMENTACAO.md).

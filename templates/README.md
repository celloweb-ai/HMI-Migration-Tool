# Sessões e inventários — 4.1.3

- `session.example.pivision`: schema/pipeline **15**, sem OCR persistido; aparência original, pacote PNG+JPG+Excel e perfil 3072 × 1806. Ajuste o caminho da origem.
- `preferences.example.json`: idioma e tema.
- `tag_map.example.csv`: estrutura do inventário de revisão; o hash de exemplo não corresponde a uma origem real.

Exporte o inventário atual em CSV/XLSX/JSON antes de editá-lo. O schema **2** usa `region_uid` persistente e `region_revision` para rejeitar edições desatualizadas, mesmo com caixas iguais ou índices reordenados. Preserve identificadores, `source_*`, assinatura da origem e `geometry`. Nunca reaproveite uma linha de uma região excluída. Inventários schema 1 podem ser lidos, mas precisam ser reexportados antes de aplicar edições.

Coordenadas finais normalizadas ou em pixels podem ser editadas; se ambas mudarem, precisam concordar. A inversão de geometria preserva dimensões numa translação mesmo com rotação. Texto, tipo e decisão seguem as validações de revisão. `unit`, `value` e `policy_action` são **derivados e somente para consulta**; para corrigir associações, use Tag e unidade desta leitura na revisão. A aplicação é transacional: uma linha inválida rejeita o arquivo inteiro.

CSV protege prefixos de fórmula com apóstrofo e marca `text_encoding=hmi-apostrophe-v1`. A reimportação retira somente o escape identificado por essa marca, preservando apóstrofos e texto original. XLSX usa células de texto; JSON conserva strings. Não remova a coluna de codificação antes de reimportar.

O ZIP principal gera automaticamente `Tags.xlsx`, com as ocorrências das telas efetivamente exportadas, coordenadas finais e referências PNG/JPG. Essa planilha é uma entrega para montagem das sobreposições, não o inventário de edição de regiões.

Sessões antigas revalidam o OCR e conservam decisões manuais compatíveis. Preferências antigas de segmentação são ignoradas porque essa integração foi retirada; isso não remove os modelos ONNX usados pelo OCR.

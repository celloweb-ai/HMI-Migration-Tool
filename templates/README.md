# Exemplos de configuração e inventário

- `session.example.pivision`: sessão 4.1.2 (schema/pipeline 13), sem OCR persistido, com aparência original, PNG, segmentação ligada e perfil fixo 3072 × 1806. Ajuste o caminho da imagem antes de abrir em outro diretório.
- `preferences.example.json`: idioma e tema da interface.
- `hmi_canvas_seg.example.json`: contrato de um modelo opcional autorizado. Substitua o SHA-256 e a autoria/licença pelos dados reais; o hash zerado é apenas um exemplo e não instala pesos.
- `tag_map.example.csv`: schema do inventário separado, em UTF-8 e RFC 4180, com coordenadas finais normalizadas e em pixels. O hash de exemplo não corresponde a uma imagem importável.

Na etapa 3, exporte um inventário da revisão atual em CSV, XLSX ou JSON antes de editá-lo. Preserve os identificadores, os campos `source_*` e `geometry`; eles validam a origem e permitem converter as coordenadas finais de volta à revisão sem acumular rotação ou recorte. No XLSX, o hash e a geometria ficam em colunas ocultas.

É possível editar as coordenadas normalizadas ou as coordenadas em pixels. Se editar ambas, elas devem concordar. O texto de selos e limites é registrado como reconhecido, sem inferir valores. A importação valida todas as linhas antes de alterar a revisão e recusa outra imagem, uma revisão desatualizada ou geometria inválida.

O ZIP da etapa 4 contém somente PNG ou JPG normalizados. O inventário é salvo separadamente por escolha do usuário.

A geometria dos inventários antigos continua sendo lida para converter coordenadas de volta à origem. As novas imagens usam o perfil fixo do app. Cada tag repetida é associada pelo ID da região, não pela primeira ocorrência do mesmo texto.

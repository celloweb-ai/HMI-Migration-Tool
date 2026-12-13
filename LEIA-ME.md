# HMI Migration Tool 4.0 — Manual rápido

Versão 4.0.0. O aplicativo prepara imagens de fundo para Experion PKS e PI Vision. Extraia o pacote completo e abra `HMI_Migration_Tool.exe` no Windows 10/11 x64. Mantenha as pastas de modelos e as DLLs junto ao executável.

1. Selecione as telas de PDFs, imagens raster compatíveis ou mídia raster de DOCX.
2. Revise o recorte, incluindo o título e os selos estáticos de segurança.
3. Configure o fundo, a limpeza e as regiões numéricas; compare com o original usando zoom, arraste e divisória. O padrão preserva selos PSD/HIPPS/ESD e limites L/LL/H/HH. Ajuste preservações manuais antes de exportar.
4. Exporte PNG sem perdas (padrão) ou JPG. O ZIP contém somente imagens. PI Vision 3072×1806 é a resolução padrão; Experion, Full HD, QHD e UHD também estão disponíveis.

Inventários CSV/XLSX/JSON são operações separadas na etapa 3, com coordenadas da imagem final. Para editar um inventário, exporte primeiro a revisão atual e preserve os campos de identidade e geometria. Existem exemplos em `templates/` no repositório.

Em Privacidade, use somente RAM ou limpe o cache OCR em disco. Isso não exclui sessões ou inventários salvos explicitamente. O OCR funciona localmente com modelos multilíngues incluídos. Nitidez fica desligada por padrão; experimente ajustes moderados somente quando a origem precisar.

Mantenha os documentos originais junto ao projeto de revisão: sessões referenciam as origens e não as incorporam. Consulte [Guia](docs/GUIA_DE_USO.md) e [Estado atual](docs/ESTADO_ATUAL.md).

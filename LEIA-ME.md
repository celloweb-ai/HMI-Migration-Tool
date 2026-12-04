# HMI Migration Tool 3.1.0

Extraia o pacote inteiro e abra **HMI_Migration_Tool.exe**. Não mova somente o EXE: `pdfium.dll`, `models/` e as licenças precisam permanecer no pacote. O uso é offline e não exige Python, Word ou Acrobat.

1. **Selecionar telas:** adicione PDF, imagens ou imagens incorporadas em DOCX. Marque as telas desejadas; nenhuma página de um documento é selecionada automaticamente.
2. **Delimitar display:** ajuste o recorte automático/manual. Reconheça os valores numéricos e marque os que devem ser apagados. Confira unidades, tags e rótulos na origem.
3. **Configurar e revisar:** o OCR da página aberta começa automaticamente. Use **Extrair tags do lote (OCR)** para analisar as demais selecionadas. Confira as regiões e a imagem normalizada usando **Dois painéis**, **Comparação**, zoom e ampliação. Ajuste fundo, filtros e resolução conforme o destino.
4. **Exportar ZIP:** selecione as telas do lote, o formato JPG/PNG e os inventários TXT/XLSX. Use **Exportar N telas**. O resultado mostra telas solicitadas, exportadas e falhas; confira os avisos. O app não sobrescreve ZIP existente.

O reconhecimento é reaproveitado nas próximas aberturas da mesma tela. Alterações na imagem, no texto do PDF ou nos modelos iniciam uma nova análise; suas marcações manuais são preservadas.

Áreas genéricas antigas/manuais sem confirmação numérica bloqueiam a exportação. Refaça o OCR ou confirme/desmarque essas regiões. **Salvar sessão** preserva decisões e referências aos arquivos; mantenha os documentos originais disponíveis.

O ZIP inclui imagens raster, `manifest.json` com parâmetros/regiões/avisos e listas de tags opcionais. No PI Vision, insira a imagem como fundo e use os inventários para configurar os valores dinâmicos. A versão atual não gera SVG nem oferece aprovação formal por elemento ou lista mestra.

Resoluções: Full HD, QHD, 4K, 8K, PI Vision (3072×1806) e Experion (3702×1940). Ampliar uma captura pequena não recupera detalhes perdidos. O pacote usa Lanczos3 quando o modelo opcional Real-ESRGAN não está instalado.

Abra **Ajuda** ou pressione **F1** para o passo a passo. Idioma e tema podem ser alterados no topo. As preferências da versão anterior são lidas para compatibilidade; novas preferências ficam na pasta do HMI Migration Tool.

Consulte o [guia de uso](docs/GUIA_DE_USO.md). Valide limpeza e legibilidade com telas reais e no ambiente PI Vision do cliente antes da aplicação operacional.

A versão 3.1.0 inclui segmentação colaborativa **ONNX v10**, quando o modelo local estiver instalado em `models/`. Em **Configurar e revisar**, escolha Automático (canvas Silver), Forçar Ativado ou Desativado e ajuste a confiança (padrão 65%). O modelo protege detalhes estáticos e complementa a limpeza; as marcações manuais de preservar regiões continuam prioritárias. A interface informa a disponibilidade e o app continua pelas heurísticas quando o modelo estiver ausente ou falhar. Consulte o README para reinstalar o pacote local e verificar os hashes.

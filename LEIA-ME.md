# HMI Migration Tool 3.1.1 — Manual rápido

Revisado em **5 de dezembro de 2026**. Este manual descreve a **3.1.1**, validada localmente e no [CI Windows aprovado](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127). O pacote dessa versão está no [artefato do GitHub Actions](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127/artifacts/15934887372); o canal Releases ainda oferece a 3.0.3, conforme a consulta desta revisão. Veja o [estado da distribuição](docs/ESTADO_ATUAL.md#validação-e-distribuição).

Para baixar a 3.1.1, entre no GitHub, baixe o artefato e extraia o ZIP portátil contido nele. Depois extraia a pasta do aplicativo. O [README](README.md#obter-o-pacote-311) detalha o download e a disponibilidade do artefato.

Extraia o pacote inteiro e abra **HMI_Migration_Tool.exe**. Mantenha `pdfium.dll`, `models/` e as licenças junto ao EXE. O uso é offline e não exige Python, Word ou Acrobat.

1. **Selecionar telas:** adicione PDF, PNG/JPG/BMP/TIFF ou DOCX com imagens raster incorporadas. Confira e marque as telas do lote.
2. **Delimitar display:** revise o recorte automático/manual. Inclua o título do processo e exclua cabeçalhos/rodapés externos. Confira números, unidades, tags e áreas a preservar.
3. **Configurar e revisar:** o OCR da página aberta começa automaticamente. Use **Extrair tags do lote (OCR)** para as demais selecionadas. Compare original e normalizada, ajuste os filtros e confirme as remoções.
4. **Exportar ZIP:** escolha resolução, JPG/PNG e listas TXT/XLSX. Confira as telas exportadas, falhas e avisos no relatório.

## Revisar a limpeza

Em **Dois painéis**, **Sincronizar zoom** acompanha a mesma área. Em **Comparação**, arraste a divisória dentro da imagem ou o slider superior. Com zoom, arraste a imagem para navegar. **100%**, **Ajustar** e ampliar ficam junto às imagens.

Confira a 100% números removidos e preservados, unidades, título, linhas e símbolos. OCR, heurísticas e modelo podem deixar resíduos ou afetar contornos; o QA automático não substitui essa revisão.

O reconhecimento automático pode ser reaproveitado em cache. Mudanças na origem, no texto PDF, nos modelos ou no pipeline podem exigir nova análise; as decisões manuais são reaplicadas. O tempo varia com o documento, a resolução e o computador.

Na 3.1.1, preservar uma leitura manualmente tem prioridade sobre remoções sobrepostas. A limpeza também mantém a conectividade das bordas dos indicadores e evita repintar o fundo inteiro de campos previstos pelo v10. Confira os números marcados e os desmarcados após ajustar as opções.

## Segmentação ONNX v10

Na revisão, escolha **Automático (canvas Silver)**, **Forçar Ativado** ou **Desativado**. A confiança padrão é **65%**. O modelo auxilia na proteção de detalhes e na limpeza de valores, status e alarmes, respeitando as opções correspondentes.

A interface mostra disponibilidade/carregamento/falha. Sem v10, o fluxo heurístico continua. A execução atual usa CPU e reutiliza o mapa recente nos ajustes de filtros. O título fica fora da área de inferência detectada; decisões manuais de preservar regiões continuam prioritárias. Veja a [integração do modelo](docs/SEGMENTACAO_ONNX_V10.md).

## Salvar e reabrir

**Salvar sessão** / `Ctrl+S` grava `.pivision`; **Abrir sessão** restaura configurações, regiões e referências às origens. Mantenha os documentos originais acessíveis: eles não são incorporados ao projeto. Idioma e tema são preferências separadas.

Sessões antigas sem identificação da origem são revalidadas na primeira revisão. Se o arquivo original mudar, confira novamente o recorte e as decisões manuais; o app reaplica preservar/remover sobre os números reconhecidos na nova origem e mantém a inclinação manual. A identificação usa tamanho e data de modificação do arquivo.

Áreas genéricas antigas/manuais sem confirmação numérica bloqueiam a exportação quando a remoção de valores está ativa. Refaça o OCR ou revise essas regiões no editor antes de exportar.

## Escolher a saída

O ZIP contém fundos raster, `manifest.json`, instruções e listas de tags opcionais. No PI Vision, o usuário insere o fundo e configura os objetos dinâmicos. O app não gera SVG, não vetoriza símbolos e não cria esses objetos.

Prefira **PNG sem perdas** para avaliar textos pequenos e linhas finas. No modo somente JPG, uma imagem que continue acima de 2.000.000 bytes na qualidade mínima de 92 falha; escolha PNG ou reduza a resolução. Em **JPG + PNG**, o PNG é preservado mesmo quando o JPG excede esse limite. ZIPs existentes não são sobrescritos.

Há presets Full HD, 2K/QHD, 4K, 8K, PI Vision (3072×1806) e Experion (3702×1940). Ampliar uma captura pequena não recupera detalhes perdidos. Real-ESRGAN é opcional e exige um modelo separado compatível; o redimensionamento padrão usa Lanczos3.

Abra **Ajuda** / **F1** ou consulte o [guia completo](docs/GUIA_DE_USO.md) e o [estado atual](docs/ESTADO_ATUAL.md).

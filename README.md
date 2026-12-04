# HMI Migration Tool

Aplicativo desktop Rust para Windows 10/11 x64 que prepara fundos de telas industriais para o PI Vision. Importa PDF, imagens e imagens incorporadas em DOCX; permite recortar, reconhecer tags, limpar valores dinâmicos e exportar JPG/PNG com inventário TXT/XLSX em um ZIP. Versão atual: **3.1.0**.

O aplicativo distribuído funciona offline, sem Python, Word ou Acrobat. PDFium, Paddle PP-OCRv5, OCRS/RTen e ONNX Runtime acompanham o pacote. Não há conexão com PI Server ou ambiente OT.

## Uso

Extraia o pacote inteiro e abra **HMI_Migration_Tool.exe**. Preserve `pdfium.dll`, `models/` e as licenças. No checkout, `Abrir_HMI_Migration_Tool.cmd` consulta a versão do projeto e abre o pacote correspondente.

1. **Selecionar telas:** importe documentos/imagens e marque as telas desejadas. Documentos começam sem páginas selecionadas.
2. **Delimitar display:** detecte ou ajuste o recorte e confira os valores marcados para remoção.
3. **Configurar e revisar:** a página aberta é analisada automaticamente. Para processar todas as selecionadas, use o OCR do lote. Confira tags, valores, unidades e filtros. Use dois painéis ou Comparação para avaliar a imagem normalizada.
4. **Exportar ZIP:** escolha resolução/formato e selecione o lote. O resultado distingue telas exportadas e falhas; arquivos existentes são preservados.

Saídas: JPG/PNG, inventários TXT/XLSX opcionais, `manifest.json` com parâmetros/regiões/avisos e instruções de importação. Resoluções: Full HD, QHD, 4K, 8K, PI Vision (3072×1806) e Experion (3702×1940). A saída é raster; não há exportação SVG, aprovação formal por elemento, lista mestra ou configuração `project.toml` nesta versão.

Valores sem concordância suficiente entre motores exigem revisão. Áreas genéricas sem confirmação numérica bloqueiam a exportação. Revise visualmente a limpeza e valide o resultado no ambiente PI Vision do cliente. O pacote padrão usa Lanczos3; há suporte opcional a Real-ESRGAN quando um modelo local compatível é fornecido, mas esse modelo não acompanha a distribuição.

Consulte o [manual rápido](LEIA-ME.md) e o [guia detalhado](docs/GUIA_DE_USO.md). Pressione **F1** para a ajuda integrada. Interface pt-BR/en-US, temas claro/escuro, sessões locais e cache de miniaturas.

## Desenvolvimento

Rust **1.99.1**, Python **3.11+** somente para provisionamento/empacotamento, Windows x64. Prefira MSVC com C++ Build Tools. No host GNU, `python tools/setup_gnu_compiler.py` prepara o compilador Zig fixado por SHA256; `tools/build.ps1` configura o ambiente.

```powershell
python tools/fetch_assets.py
python tools/fetch_assets.py --offline
.\tools\build.ps1
.\target\release\hmi-migration-tool.exe --self-test evidence\verified-3.1.0
.\target\release\hmi-migration-tool.exe --ui-smoke evidence\interface-final-3.1.0
python tools/package.py
```

Use uma pasta nova em cada autoteste. `--self-test` carrega os dois runtimes OCR, analisa a demonstração e um PDF sintético, exporta um lote e verifica PNG/TXT/XLSX/manifesto, bloqueio de áreas genéricas, cancelamento e preservação de ZIP existente. Os cinco testes opcionais de PDFs reais dependem de arquivos locais e não são executados no CI.

`--inspect <pasta-nova> --page 93 <arquivo.pdf>` verifica uma página real, grava as imagens com remoção ligada/desligada e um relatório local. Também aceita uma sessão `.pivision` como entrada. Os documentos e as evidências do cliente permanecem fora do Git e dos pacotes distribuídos.

`--ui-smoke` captura 20 estados reais em ambos os idiomas/temas sem salvar preferências. `--session`, `--step 0..3` e `--screenshot` também estão disponíveis; consulte `--help`. `HMI_MIGRATION_CACHE_DIR` permite isolar o cache; `PIVISION_CACHE_DIR` continua aceito para compatibilidade.

`tools/package.py` compila os fontes atuais antes de empacotar, verifica os hashes dos modelos, reúne licenças/DLLs e executa o autoteste sobre o executável portátil. Confere dependências PE e gera `release/HMI_Migration_Tool_3.1.0_Windows_x64_Portatil.zip` com `self-test.json` e `SHA256SUMS.txt`. Modelos, caches, evidências e pacotes gerados ficam fora do Git. O manifesto de downloads está versionado em `runtime/asset-manifest.json`; os downloads acontecem somente no preparo, nunca no app distribuído.

O CI Windows executa provisionamento, formatação, Clippy, testes, auditoria de dependências/licenças, build, empacotamento e aceitação do executável portátil.

## Licenças

Código do aplicativo: [MIT](LICENSE). Crates OCRS/RTen: MIT/Apache-2.0. Pesos OCRS de Robert Knight: CC-BY-SA-4.0, com atribuição/licença incluídas. PP-OCRv5: Apache-2.0. ONNX Runtime: MIT. Noto Sans: OFL-1.1. PDFium e demais componentes preservam as respectivas licenças no pacote.

## Segmentação colaborativa ONNX v10 (opcional)

Instale o pacote local fornecido pelo usuário com:

```powershell
python tools/install_hmi_seg.py "C:\caminho\uaru_hmi_canvas_seg_v10_ort_bundle.zip"
python tools/fetch_assets.py --offline
```

O instalador valida os SHA-256 de `uaru_hmi_canvas_seg_v10.onnx` e `uaru_hmi_canvas_seg_v10.json` contra `runtime/asset-manifest.json` e grava os arquivos em `runtime/models/`. Para um pacote portátil existente, coloque ambos em `models/`, ao lado dos demais modelos. A descoberta prioriza essa pasta junto ao executável. `tools/build.ps1` verifica os assets locais opcionais; `tools/package.py` inclui os arquivos presentes e validados. O fetch remoto dos modelos OCR permanece independente. O modelo local e os documentos do cliente ficam fora do Git.

Em **Configurar e revisar → Segmentação ONNX v10**, escolha **Automático (canvas Silver)**, **Forçar Ativado** ou **Desativado**. Automático reconhece o fundo Silver do domínio de treinamento; Forçar aplica o modelo em outros fundos. A confiança mínima padrão é **0,65**. A interface indica disponibilidade, carregamento e fallback.

O modelo complementa OCR e heurísticas: protege tubulações, rótulos e símbolos; complementa a limpeza de caixas de valores e alarmes; badges exigem confiança de pelo menos 0,75 ou confirmação por uma caixa candidata. Unidades, tags e decisões manuais de preservar áreas têm proteção adicional. Remoções numéricas confirmadas e limpezas geométricas validadas de alarmes, ponteiros e controles mantêm prioridade quando a classificação do modelo entra em conflito com elas. O título do processo continua na saída e fica fora da área de inferência. As opções globais de remover valores, status e alarmes continuam controlando suas respectivas classes.

A inferência usa o mesmo ambiente ONNX Runtime do OCR, em tiles de 512 px com sobreposição de 32 px, descartando 16 px nas junções. A segmentação recente é reutilizada ao ajustar filtros. Ausência ou falha do modelo mantém o fluxo heurístico e registra um aviso local. O estágio de inspeção `onnx_seg_mask` mostra a classificação sobre a imagem; `onnx_seg_cleanup` mostra a limpeza complementar. As validações existentes de máscaras manuais e exportação continuam ativas.

Teste real opcional: `cargo test --locked real_model_contract_probabilities_and_cache -- --ignored`. Os testes comuns usam fixtures sintéticas para segmentação e verificam o fluxo heurístico independentemente da presença do modelo.

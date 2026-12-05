# HMI Migration Tool

Aplicativo desktop em Rust para Windows 10/11 x64 que prepara **imagens de fundo** de telas industriais para o PI Vision. A versão dos fontes é **3.1.1**. Documentação revisada em **5 de dezembro de 2026** contra o código e as validações disponíveis.

Importa PDF, imagens raster e imagens raster incorporadas em DOCX; permite selecionar telas, recortar o display, reconhecer tags, remover elementos dinâmicos e exportar JPG/PNG com inventários TXT/XLSX. O pacote funciona offline, sem Python, Word ou Acrobat. Não há conexão com PI Server nem configuração automática de objetos no PI Vision.

A **3.1.1** foi validada no commit [`2e6ffe5`](https://github.com/celloweb-ai/HMI-Migration-Tool/commit/2e6ffe550e3b9f59a4cf0b80b3cc397b77a1ad0a), com [CI Windows aprovado em todas as etapas](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127) e pacote portátil disponível como artefato do GitHub Actions. A última publicação em **Releases**, conferida em 5 de dezembro de 2026, continua sendo a [v3.0.3](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v3.0.3). Veja a distinção entre esses canais no [estado atual](docs/ESTADO_ATUAL.md#validação-e-distribuição).

## Obter o pacote 3.1.1

1. Abra o [artefato HMI-Migration-Tool-Windows-x64](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127/artifacts/15934887372) da execução aprovada. O download de artefatos exige uma sessão no GitHub.
2. Extraia o arquivo baixado e depois o ZIP portátil contido nele, `HMI_Migration_Tool_3.1.1_Windows_x64_Portatil.zip`.
3. Na pasta extraída do aplicativo, execute **HMI_Migration_Tool.exe**, mantendo os demais arquivos juntos.

O artefato foi conferido como disponível em 5 de dezembro de 2026, com expiração informada pelo GitHub em **5 de março de 2027**. Depois da expiração, consulte [execuções posteriores](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml) ou gere o pacote pelos comandos de desenvolvimento abaixo. O pacote contém `SHA256SUMS.txt` e `self-test.json`.

## Começar a usar

Extraia o pacote inteiro e abra **HMI_Migration_Tool.exe**. Mantenha `pdfium.dll`, `models/` e as licenças junto ao EXE. No checkout, `Abrir_HMI_Migration_Tool.cmd` abre o pacote correspondente a `Cargo.toml`; é necessário gerar esse pacote antes de usar o atalho.

1. **Selecionar telas:** importe os arquivos e marque as páginas/imagens desejadas. Confira a seleção antes de iniciar o lote.
2. **Delimitar display:** revise a moldura detectada ou ajuste o recorte. Inclua o título do processo que deve permanecer na saída.
3. **Configurar e revisar:** a página aberta é analisada automaticamente. Use **Extrair tags do lote (OCR)** para as demais selecionadas. Confira regiões e limpeza em **Dois painéis** ou **Comparação**; divisória, zoom e navegação ficam disponíveis na área das imagens.
4. **Exportar ZIP:** escolha resolução, JPG/PNG e inventários. Confira telas exportadas, falhas e avisos no relatório.

**Salvar sessão** / `Ctrl+S` grava um projeto `.pivision` com configurações, regiões e referências às origens. Mantenha os documentos originais acessíveis: eles não são incorporados à sessão. A interface oferece pt-BR/en-US, temas claro/escuro e ajuda por **F1**.

Veja o [manual rápido](LEIA-ME.md) e o [guia de uso](docs/GUIA_DE_USO.md).

## Saídas e limites

- JPG, PNG ou ambos, com perfil sRGB; inventários TXT/XLSX opcionais, `manifest.json` e instruções no ZIP.
- Full HD (1920×1080), 2K/QHD (2560×1440), 4K (3840×2160), 8K (7680×4320), PI Vision (3072×1806) e Experion (3702×1940).
- JPG tenta qualidade entre a configurada (até 95) e 92 para ficar abaixo de 2.000.000 bytes. Se não couber, aquela tela falha no modo somente JPG; em JPG + PNG, o PNG é preservado e um aviso é registrado.
- Falhas são informadas por tela; ZIPs existentes são preservados. Regiões genéricas sem confirmação numérica bloqueiam a exportação até revisão quando a remoção de valores está ativa.
- OCR, heurísticas e modelo podem deixar resíduos ou afetar contornos. O QA Gate verifica critérios automáticos, como dimensões e indicadores residuais; a revisão visual de números, unidades, linhas e símbolos continua necessária.

Não há exportação SVG, vetorização de símbolos, aprovação formal por elemento, lista mestra ou configuração `project.toml`. Aumentar a resolução não recupera informação ausente na origem. O redimensionamento padrão usa Lanczos3; Real-ESRGAN exige um modelo local separado compatível, que não acompanha o provisionamento padrão.

## OCR e segmentação ONNX v10

Paddle PP-OCRv5, OCRS/RTen e o texto nativo de PDFs colaboram no reconhecimento. Resultados automáticos podem ser reutilizados em cache; mudanças na origem, no texto PDF, nos modelos ou no pipeline invalidam o reconhecimento correspondente. Atualizações de interface não invalidam esse cache. Decisões manuais são reaplicadas ao reconhecimento atualizado. O ganho de desempenho depende da página e do computador.

O v10 é um **auxílio opcional** à proteção e à limpeza. Seus dois arquivos já estão versionados em `runtime/models/`; os demais modelos OCR/runtime são provisionados pelo manifesto. Opcional significa que ausência ou falha do v10 mantém o fluxo heurístico.

Em **Configurar e revisar → Segmentação ONNX v10**:

| Modo | Comportamento |
|---|---|
| Automático (canvas Silver) | Aplica o v10 quando a imagem atende à verificação de fundo Silver do app. |
| Forçar Ativado | Tenta o v10 também em outros fundos, exigindo conferência do resultado fora do domínio Silver. |
| Desativado | Usa OCR e heurísticas sem segmentação v10. |

A confiança padrão é **65%**. A interface informa disponibilidade, carregamento ou falha. O backend atual é **CPU**. A inferência compartilha o ambiente ONNX Runtime do OCR e usa tiles de 512 px, overlap de 32 px e descarte de 16 px nas junções. A sessão e o mapa recente são reutilizados durante ajustes de filtros.

Classes estáticas acrescentam proteção; classes dinâmicas complementam valores, badges e alarmes conforme as opções de remoção. Decisões manuais de preservar áreas e remoções confirmadas por OCR/limpezas geométricas têm prioridade nos conflitos tratados. Na 3.1.1, a limpeza preserva a conectividade das bordas antes de aplicar a proteção semântica e remove tinta sem repintar todo o campo. O título é mantido fora da área de inferência detectada. Esses mecanismos não garantem a preservação perfeita de todo detalhe.

Consulte o [contrato e a integração do modelo](docs/SEGMENTACAO_ONNX_V10.md). Para reinstalar a partir do bundle local:

```powershell
python tools/install_hmi_seg.py "C:\caminho\uaru_hmi_canvas_seg_v10_ort_bundle.zip"
python tools/fetch_assets.py --verify-optional --offline
```

O instalador verifica os SHA-256 de ambos os arquivos. No pacote portátil, eles ficam em `models/` junto ao EXE. O empacotador inclui os arquivos presentes e válidos. O app não baixa o v10 durante o uso.

Os atributos Git preservam os bytes dos assets v10, inclusive o JSON, sem conversão de quebras de linha no checkout Windows. O hash corresponde ao arquivo completo, não apenas aos valores do JSON.

## Desenvolvimento e verificação

Use Rust **1.99.1**, Python **3.11+** para os scripts e Windows x64. Prefira MSVC com C++ Build Tools. No host GNU, `python tools/setup_gnu_compiler.py` prepara o Zig fixado por hash; `tools/build.ps1` configura o compilador e o ambiente de build.

```powershell
python tools/fetch_assets.py
python tools/fetch_assets.py --offline
python -m unittest discover -s tools -p test_optional_assets.py
.\tools\build.ps1
cargo check --workspace --locked
cargo test --locked real_model_contract_probabilities_and_cache -- --ignored
.\target\release\hmi-migration-tool.exe --self-test evidence\acceptance-nova
.\target\release\hmi-migration-tool.exe --ui-smoke evidence\interface-nova
python tools/package.py
```

Os comandos `cargo` pressupõem o ambiente/toolchain configurado. O build completo verifica formatação, Clippy sem avisos e testes comuns antes da versão otimizada. Cinco testes ignorados dependem de PDFs locais. O contrato real v10 também é ignorado na suíte comum; o CI o executa separadamente quando o modelo está instalado.

Use uma pasta de saída nova em cada inspeção/autoteste. `--self-test` verifica runtimes OCR, imagem/PDF sintético, lote e saídas, bloqueios, cancelamento e preservação de ZIP existente. `--ui-smoke` captura 20 estados da interface sem gravar preferências.

```powershell
.\target\release\hmi-migration-tool.exe --inspect evidence\pagina-nova --page 93 "C:\documentos\origem.pdf"
.\target\release\hmi-migration-tool.exe --inspect evidence\sessao-nova "C:\projetos\revisao.pivision"
```

`--inspect` gera evidências locais de uma página, incluindo variantes com valores removidos/preservados, geometria, regiões e QA. Sua sessão de revisão corresponde à página inspecionada. Os traces `onnx_seg_mask` e `onnx_seg_cleanup` aparecem quando o v10 é aplicado. `--session`, `--step 0..3`, `--screenshot` e os demais argumentos constam de `--help`; não há flags CLI específicas do v10.

`HMI_MIGRATION_CACHE_DIR` isola o cache; `PIVISION_CACHE_DIR` é aceito por compatibilidade. Documentos, sessões e evidências do cliente ficam fora dos commits e pacotes. `runtime/models/` é ignorado para novos assets gerados/provisionados, mas os arquivos v10 já rastreados continuam no Git.

O empacotador compila os fontes atuais, valida modelos, copia documentos/licenças, executa a aceitação do EXE portátil, verifica dependências PE e gera `SHA256SUMS.txt`. O [CI de referência da 3.1.1](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127) aprovou provisionamento, formatação, Clippy, suíte comum, contrato ONNX, auditorias de dependências/licenças, empacotamento, aceitação e upload do artefato.

A validação local executou **126 testes Rust distintos**: 120 comuns, cinco testes com PDF e um contrato real ONNX, além de três testes Python de assets e 20 estados da interface. Os cinco testes com PDF usam um documento local e não fazem parte do CI público. Repetições da suíte não aumentam essa contagem. Escopo, resultados visuais e limites estão na [auditoria](docs/AUDITORIA_3.1.1.md) e no [estado verificado](docs/ESTADO_ATUAL.md#validação-e-distribuição).

## Documentação

| Documento | Finalidade |
|---|---|
| [LEIA-ME](LEIA-ME.md) | Primeiros passos no executável portátil. |
| [Guia de uso](docs/GUIA_DE_USO.md) | Controles, revisão, sessões, exportação e diagnóstico. |
| [Estado atual](docs/ESTADO_ATUAL.md) | Escopo, limitações, evidências e distribuição. |
| [Modelo v10](docs/SEGMENTACAO_ONNX_V10.md) | Contrato, execução e colaboração com as heurísticas. |
| [Auditoria 3.1.1](docs/AUDITORIA_3.1.1.md) | Falhas corrigidas, cobertura, recursos e limites da verificação. |
| [Histórico](CHANGELOG.md) | Alterações por versão, preservando o contexto anterior. |

`runtime/models/Prompt` é uma referência histórica identificada como tal. Não há manuais PDF, DOC/DOCX, ODT ou RTF versionados no repositório verificado; PDF/DOCX no fluxo são entradas do app. Licenças de terceiros mantêm seus textos originais.

## Licenças

Código do app: [MIT](LICENSE). OCRS/RTen: MIT/Apache-2.0. Pesos OCRS de Robert Knight: CC-BY-SA-4.0, com atribuição/licença no pacote. PP-OCRv5: Apache-2.0. ONNX Runtime: MIT. Noto Sans: OFL-1.1. PDFium e demais componentes preservam suas licenças e avisos. Consulte `THIRD_PARTY.md` e `licenses/` no pacote gerado. As métricas do JSON v10 descrevem a avaliação de origem do modelo, não uma garantia de precisão ou desempenho do app.

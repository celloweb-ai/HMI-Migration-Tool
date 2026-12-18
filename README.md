# HMI Migration Tool 4.1.2

[![CI Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml/badge.svg)](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml)

Aplicativo desktop Rust para preparar fundos raster de displays Honeywell Experion PKS e AVEVA PI Vision. A versão **4.1.2** corrige a limpeza de leituras numéricas, indicadores MOS, triângulos de alarme e selos acionados, preserva os contornos das válvulas e centraliza o título do sinótico sem reamostrar suas letras. Veja [correções de qualidade](docs/QUALIDADE_4.1.2.md). A aceitação e a publicação desta branch são registradas em [Estado atual](docs/ESTADO_ATUAL.md).

Entradas mantidas: PDF, PNG/JPG/JPEG/BMP/TIF/TIFF e imagens raster incorporadas em DOCX. WebP, GIF, EMF e WMF não integram o escopo. Os documentos e inventários do usuário permanecem locais.

## Fluxo 4.1.2

O fluxo é **Selecionar telas → Delimitar → Revisar → Exportar**. Uma ação principal avança cada etapa; etapas futuras aguardam seus pré-requisitos. Os menus Arquivo, Ajuda e Preferências guardam as ações de sessão, demonstração, idioma e tema. A comparação mantém zoom sincronizado, arraste, divisória e tela ampliada junto às imagens.

A revisão analisa automaticamente o que estiver pendente e verifica o lote antes da exportação. Voltar preserva decisões e recortes válidos. Desfazer/refazer e a retomada de sessões revalidam o avanço. Veja a [matriz de implementação e evidências](docs/FLUXO_E_FIDELIDADE_4.1.2.md).

![Revisão com tema claro](assets/help/step3_review.png)

## Processamento e saída

O ZIP exportado contém somente imagens **PNG sem perdas (padrão)** ou **JPG**. O perfil de saída do aplicativo é fixo em **3072 × 1806 px**. JPG é a única alternativa, com qualidade fixa de **95**. A proporção da origem é preservada por letterbox; não há limite artificial de 2 MB para JPG.

Prévia, exportação, inventários e QA compartilham a geometria de recorte, remoção de barras, rotação e enquadramento final. O título é preservado e centralizado na faixa do sinótico. Os identificadores PSD/HIPPS/ESD e os limites L/LL/H/HH são preservados por padrão. Novas sessões preservam a aparência original e as cores dos selos. Efeitos legados de neutralização, paleta, placeholders e acabamento continuam identificados nas sessões antigas; Restaurar ajustes os substitui explicitamente pelos padrões atuais, com desfazer. A limpeza numérica exige confirmação e respeita as áreas preservadas manualmente.

O OCR usa **PaddleOCR PP-OCRv6 Tiny + Small multilíngue**, em tiles nativos sobrepostos, confirmação rec-only em lote e aproveitamento de texto vetorial PDF. O cache usa SHA-256 e pode ser limpo ou limitado à RAM. DirectML é opcional, com runtime separado e fallback CPU; a medição de desempenho disponível foi feita em CPU. Veja [Refatoração 4.0](docs/REFATORACAO_4.0.md).

**Confirmar recortes** inicia a preparação automática do lote com prioridade para a tela em foco. Comparações prontas ficam disponíveis durante o processamento das demais. OCR e mapas ONNX compatíveis são reaproveitados na revisão e exportação; cancelamento preserva resultados válidos. Veja [preparação automática](docs/PREPARACAO_AUTOMATICA_4.1.2.md).

No benchmark histórico da **4.0**, em três rodadas locais, a mediana de OCR caiu de 41,7 s para 8,2 s (**80,3%**), mantendo 43 tags e os 21 valores confirmados da referência. O fixture PT-BR teve 13/13 itens reconhecidos. O [relatório de validação](docs/VALIDACAO_4.0.md) descreve método, testes e limites.

Na etapa 3, os inventários CSV UTF-8, XLSX e JSON são exportados/importados separadamente do ZIP. Sessões guardam referências às origens e decisões de revisão; não incorporam os documentos. Os [templates](templates/README.md) descrevem os formatos.

## Modelo opcional de segmentação

Nenhum modelo treinado em documentos de cliente é distribuído. O fluxo OCR/heurístico funciona sem segmentação. Um modelo local autorizado usa `hmi_canvas_seg.onnx` e `hmi_canvas_seg.json`, com SHA-256, licença e mapa de classes declarativo. A ação das classes estáticas é `preserve_static`; a redistribuição é desligada por padrão.

O fixture ONNX em `tests/fixtures/` é sintético, não treinado, e serve apenas para validar o contrato de inferência. Não é um modelo de segmentação para uso em produção.

## Portátil no Windows — uso interno

Depois de baixar o ZIP da origem interna autorizada, **desbloqueie o ZIP antes de extrair**: botão direito no arquivo → Propriedades → Desbloquear → Aplicar. Como alternativa, use PowerShell:

```powershell
Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.2_Windows_x64_Portatil.zip'
```

Extraia todo o pacote, execute **`Desbloquear.cmd`** por duplo clique e depois abra `HMI_Migration_Tool.exe`. O script remove a marca de download dos arquivos da própria pasta e subpastas, informa falhas e retorna código diferente de zero se algum arquivo não puder ser processado. Se o Actions entregar um ZIP externo contendo o `Portatil.zip`, desbloqueie cada ZIP antes da respectiva extração.

O MOTW (`Zone.Identifier`) é aplicado no computador de destino durante o download; removê-lo no runner não evita a marca no próximo download. `Unblock-File` remove esse fluxo, conforme a [documentação da Microsoft](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/unblock-file?view=powershell-5.1). O wrapper usa `ExecutionPolicy Bypass` somente no processo iniciado, sem alterar políticas globais, registro ou GPO.

Também é possível obter o artefato por [`gh run download`](https://cli.github.com/manual/gh_run_download), ou distribuir o pacote por compartilhamento interno ou Intune conforme a política da organização. Veja o [guia do portátil](LEIA-ME.md#desbloqueio-do-pacote-no-windows) para o procedimento completo. O desbloqueio não assina o executável nem substitui regras de segurança corporativas.

O CI também gera MSI e Setup EXE por usuário, com verificação do payload e testes de instalação/desinstalação. Consulte [Instaladores Windows](docs/INSTALADORES_WINDOWS.md) e [Correções da auditoria](docs/CORRECOES_AUDITORIA_4.1.1.md).

## Desenvolvimento

Use Windows 10/11 x64, Rust 1.99.1 e Python 3.11+. Provisione assets com `python tools/fetch_assets.py`, valide com `tools/build.ps1` e gere a distribuição com `python tools/package.py`. Regenerar imagens sintéticas exige Pillow. O pacote portátil inclui runtimes, modelos públicos, licenças e relatório de autoteste, funcionando sem download durante o uso.

Os checks incluem fmt, Clippy sem avisos, testes Rust/Python, contrato ONNX sintético, cargo-audit, cargo-deny, integridade dos assets e aceitação do executável portátil. O autoteste `HMI_Migration_Tool.exe --self-test <nova-pasta>` valida OCR real, exportação, pixels, selos, ausência de halos e coordenadas finais sem abrir a interface.

O CI verifica neutralidade da árvore versionada e do pacote. A neutralidade da árvore atual não remove arquivos de commits, tags ou artefatos históricos.

## Documentação

- [Guia de uso](docs/GUIA_DE_USO.md)
- [Manual rápido](LEIA-ME.md)
- [Estado atual](docs/ESTADO_ATUAL.md)
- [Qualidade 4.1.2](docs/QUALIDADE_4.1.2.md)
- [Validação 4.1](docs/VALIDACAO_4.1.md)
- [Validação histórica 4.0](docs/VALIDACAO_4.0.md)
- [Segmentação opcional](docs/SEGMENTACAO_ONNX.md)
- [Histórico](CHANGELOG.md)

## Licenças

Código do app: MIT. Pesos e runtimes públicos mantêm suas licenças e atribuições. Os textos de terceiros são preservados no pacote.

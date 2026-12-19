# HMI Migration Tool 4.1.4 — em desenvolvimento

[![CI Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml/badge.svg)](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml)

Aplicativo desktop Rust para preparar fundos raster de displays industriais para PI Vision. Processamento local, sessões de revisão e inventário de tags. Veja [estado e validação](docs/ESTADO_ATUAL.md) e [correções dos 21 achados](docs/CORRECOES_AUDITORIA_4.1.3.md).

## Fluxo

**Selecionar telas → Delimitar → Revisar e exportar.** Adicionar arquivos abre inicialmente todos os formatos aceitos: PDF, DOCX com mídia raster e PNG/JPG/JPEG/BMP/TIF/TIFF. Um documento ou um lote de imagens por sessão. TIFF multipágina é recusado com orientação para separar os quadros; nenhum quadro é descartado silenciosamente. WebP/GIF/EMF/WMF permanecem fora do escopo.

Confirmar recortes inicia automaticamente a preparação do lote com foco primeiro. Comparações prontas ficam disponíveis enquanto o restante é processado. O progresso distingue **Reconhecendo texto (OCR)**, **Reutilizando OCR** e **Preparando comparação**. Voltar, retomar e editar decisões reaproveitam análises compatíveis; mudar a origem, o reconhecimento ou o recorte invalida as dependências correspondentes. Cancelar preserva resultados concluídos.

Em Revisar, a lista de pendências destaca a região e oferece decisões explícitas. Proteger e Manter têm prioridade. O comando **Exportar ZIP** acompanha a fila, valida a revisão e abre o destino. Origem ou política modificada, remoção solicitada não confirmada e falha de QA impedem publicar a revisão GUI. Não existe quarta tela de exportação.

Em **MOS e alarmes**, cada ocorrência de M/MOS e dos limites L/LL/H/HH pode ser marcada para retirada ou desmarcada para manutenção no sinótico. **Ver na imagem** localiza o elemento. As escolhas ficam salvas na sessão, permitem desfazer/refazer e valem para a prévia e para as imagens exportadas. Unidades L (litros) e h (horas) não entram nessa lista.

**Ajuda → Guia de uso**, ou **F1**, abre o manual completo com índice e busca sem distinção de acentos. Os 13 assuntos cobrem instalação, seleção, recorte, OCR, revisão, comparação, ajustes, exportação, inventário, sessões, solução de problemas e atalhos. O conteúdo acompanha o idioma escolhido e é incorporado dos mesmos guias entregues no pacote.

## Saída e fidelidade

Um ZIP contém **PNG sem perdas + JPG de qualidade 100 por tela**, na pasta `displays/`, e **Tags.xlsx** consolidado na raiz. Os dois formatos são codificados diretamente da mesma imagem RGB final. PNG preserva exatamente os pixels; JPG continua sendo compressão com perdas. Não há limite artificial de 2 MB.

O perfil fixo é **3072 × 1806 px**, com proporções preservadas. Prévia, QA, inventários e exportação compartilham geometria. O título permanece centralizado; faixas superiores comprovadamente vazias são aproveitadas sem esticar símbolos. Leituras confirmadas são retiradas preservando unidades, contornos e regiões protegidas. A limpeza de status retira BAD e os limites de alarme confirmados L/LL/H/HH; unidades L (litros) e h (horas) continuam protegidas. PSD vermelho acionado e preenchimentos comprovados de bombas e válvulas são neutralizados. R/U/T/O ficam em quatro quadrados vazados com letras e contornos cinza. Indicadores de nível ficam vazios, preservando paredes e graduações. ESD/HIPPS mantêm sua identificação; escolhas manuais prevalecem.

Esta branch prepara a versão 4.1.4. A versão distribuída é a [4.1.3](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v4.1.3); as correções desta rodada não substituem seus pacotes. Consulte a validação no estado atual e a [auditoria de ruídos de remoção](docs/AUDITORIA_RUIDOS_4.1.4.md).

`Tags.xlsx` contém ocorrências de tags, valor original e unidade quando a associação é inequívoca, coordenadas normalizadas e em pixels e os nomes das duas imagens. Associações ambíguas ficam vazias para revisão. O inventário de **edição da revisão** em CSV/XLSX/JSON continua como ação secundária e não substitui a planilha automática. Veja [templates e schema 2](templates/README.md).

O OCR usa PaddleOCR PP-OCRv6 Tiny/Small, texto PDF quando disponível, tiles e confirmação local. ONNX Runtime e seus modelos públicos são dependências do **OCR**. A integração opcional de segmentação foi retirada integralmente: não há preferência, instalador, contrato ou aviso de modelo de segmentação ausente. DirectML continua opcional para OCR, com fallback CPU.

## Portátil no Windows — uso interno

Depois de baixar o ZIP da origem interna autorizada, **desbloqueie o ZIP antes de extrair**: botão direito no arquivo → Propriedades → Desbloquear → Aplicar. Como alternativa, use PowerShell:

```powershell
Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.3_Windows_x64_Portatil.zip'
```

Extraia todo o pacote, execute **`Desbloquear.cmd`** por duplo clique e depois abra `HMI_Migration_Tool.exe`. O script remove a marca de download dos arquivos da própria pasta e subpastas, informa falhas e retorna código diferente de zero se algum arquivo não puder ser processado. Se o Actions entregar um ZIP externo contendo o `Portatil.zip`, desbloqueie cada ZIP antes da respectiva extração.

O MOTW (`Zone.Identifier`) é aplicado no computador de destino durante o download; removê-lo no runner não evita a marca no próximo download. `Unblock-File` remove esse fluxo, conforme a [documentação da Microsoft](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/unblock-file?view=powershell-5.1). O wrapper usa `ExecutionPolicy Bypass` somente no processo iniciado, sem alterar políticas globais, registro ou GPO.

Também é possível obter o artefato por [`gh run download`](https://cli.github.com/manual/gh_run_download), ou distribuir o pacote por compartilhamento interno ou Intune conforme a política da organização. Veja o [guia do portátil](LEIA-ME.md#desbloqueio-do-pacote-no-windows) para o procedimento completo. O desbloqueio não assina o executável nem substitui regras de segurança corporativas.

O CI também gera MSI e Setup EXE por usuário, com verificação do payload e testes de instalação/desinstalação. Consulte [Instaladores Windows](docs/INSTALADORES_WINDOWS.md) e [Correções da auditoria](docs/CORRECOES_AUDITORIA_4.1.1.md).


## Desenvolvimento e documentação

Windows 10/11 x64, Rust 1.99.1 e Python 3.11+. `python tools/fetch_assets.py` provisiona os assets; `tools/build.ps1` valida; `python tools/package.py` compila e empacota. O CI mantém fmt, Clippy, testes Rust/Python, aceitação OCR real, audit, deny, neutralidade, portátil e instalação/desinstalação MSI/Setup. Não foram adicionadas dependências Rust/Python.

- [Guia de uso](docs/GUIA_DE_USO.md)
- [User guide — English](docs/USER_GUIDE.md)
- [Manual do portátil](LEIA-ME.md)
- [Estado atual e limites](docs/ESTADO_ATUAL.md)
- [Correções A01–A21](docs/CORRECOES_AUDITORIA_4.1.3.md)
- [Histórico](CHANGELOG.md)

Código MIT. Pesos e runtimes públicos mantêm suas próprias licenças e atribuições. Documentos, capturas e pesos de cliente não integram o repositório.

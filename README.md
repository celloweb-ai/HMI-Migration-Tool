# HMI Migration Tool 4.1.7

[![CI Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml/badge.svg)](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml)

Aplicativo desktop Rust para preparar fundos raster de displays industriais para PI Vision. Processamento local, sessões de revisão e inventário de tags. Veja [estado e validação](docs/ESTADO_ATUAL.md) e [correções dos 21 achados](docs/CORRECOES_AUDITORIA_4.1.3.md).

## Fluxo

**Selecionar telas → Delimitar → Revisar → Exportar.** Adicionar arquivos abre todos os formatos aceitos: PDF, DOCX com mídia raster e PNG/JPG/JPEG/BMP/TIF/TIFF. Uma sessão recebe um documento ou um lote de imagens. TIFF multipágina deve ser separado; WebP/GIF/EMF/WMF ficam fora do escopo.

Confirmar recortes inicia a preparação automática, com prioridade para o foco. Durante o OCR, o texto vermelho pulsa e uma barra sem animação circular mostra blocos e conferências realmente concluídos. Após o reconhecimento, Original e Normalizada aparecem em dois painéis. Resultados compatíveis são reutilizados; cancelar conserva o concluído.

A limpeza retira leituras confirmadas com prova numérica e modos **M/M*/MSUO/ASUO/SBY/DTY**. MOS e placas UCP/LCP são preservados com letras escuras em retângulo cinza claro. **Unidades e alarmes L/LL/H/HH são sempre preservados**, inclusive em sessões antigas. Campos compostos exigem separação comprovada. Em tabelas identificadas de limites de nível, retiram-se os números, preservando siglas, unidades e grade. Campos variáveis dos seletores identificados são esvaziados; referências de equipamentos continuam no inventário.

A imagem normalizada, o PNG e o JPG aceitam somente branco, preto e tons de cinza. A origem continua intacta para comparação. O QA verifica as cores finais e conserva os controles de resíduos, unidades e contornos baseados na origem.

**Pendências** pertence sempre à tela em foco. Anterior e Próxima localizam a ocorrência com destaque piscante na original. Confirme a análise ou a remoção indicada; as decisões ficam identificadas na lista e a qualidade é recalculada. Não há ferramentas de desenho ou criação de regiões. As informações de preservação, regras da estação e diagnóstico ficam em Ajuda. A quarta etapa resume PNG, JPG e Tags.xlsx e oferece uma única ação Exportar ZIP.

A limpeza preserva sinais tracejados que cruzam caixas OCR e remove seletores comprovados da estação na faixa superior, conservando o título. Veja a [correção de contornos e navegação](docs/CORRECAO_CONTORNOS_E_NAVEGACAO_4.1.5.md).

**F1** ou **Ajuda → Guia de uso** abre o manual PT/EN com índice e busca. Passe o cursor sobre botões, ícones e campos para ver ajuda contextual, inclusive quando desabilitados.

## Saída e fidelidade

Um ZIP contém **PNG sem perdas + JPG de qualidade 100 por tela**, na pasta `displays/`, e **Tags.xlsx** consolidado na raiz. Os dois formatos são codificados diretamente da mesma imagem RGB final. PNG preserva exatamente os pixels; JPG continua sendo compressão com perdas. Não há limite artificial de 2 MB.

O perfil fixo é **3072 × 1806 px**, com proporções preservadas. Prévia, QA, inventários e exportação compartilham geometria. O título permanece centralizado; faixas superiores comprovadamente vazias são aproveitadas sem esticar símbolos. Leituras confirmadas são retiradas preservando unidades, contornos e regiões protegidas. A limpeza de status retira BAD e os modos previstos; MOS e L, LL, H e HH permanecem. Preenchimentos cinza escuros comprovados de níveis, válvulas, atuadores e campos circulares passam a claros, conservando textos, unidades, contornos e graduações. PSD, ESD e HIPPS mantêm sua identificação em preto sobre cinza claro. Letras de comando A/R/U/O usam quadrados individuais com borda preta, fundo cinza claro e glifos pretos preservados da origem. Indicadores de nível ficam vazios, preservando paredes e graduações; proteções automáticas e existentes têm prioridade.

Os pacotes da [versão 4.1.7](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v4.1.7) incluem o portátil, MSI e Setup EXE. As versões anteriores permanecem no histórico. Consulte as [notas desta versão](docs/RELEASE_4.1.7.md), a [validação de OCR, placas e revisão](docs/CORRECOES_OCR_SETPOINTS_E_REVISAO.md) e a [auditoria de ruídos de remoção](docs/AUDITORIA_RUIDOS_4.1.4.md).

`Tags.xlsx` lista as tags elegíveis pela geometria final, incluindo identificadores literais que não correspondem ao padrão de normalização. Para cada ocorrência, registra a leitura original, a unidade quando a associação é inequívoca, as coordenadas normalizadas e em pixels e os nomes das duas imagens. A leitura original permanece na planilha após sua retirada da imagem. Associações ambíguas ficam vazias para revisão. O inventário de **edição da revisão** em CSV/XLSX/JSON continua como ação secundária e não substitui a planilha automática. Veja [templates e schema 2](templates/README.md).

O OCR usa PaddleOCR PP-OCRv6 Tiny/Small, texto PDF quando disponível, tiles e confirmação local. O modelo **v12 de preenchimentos neutros** está incorporado ao executável e atua automaticamente na mesma preparação usada pela prévia e exportação, conservando textos e proteções. Usa ONNX Runtime CPU, sem instalação de pesos ou controles adicionais. DirectML continua opcional para OCR, com fallback CPU. Consulte o [contrato de integração e validação](docs/INTEGRACAO_MODELO_V12.md).

## Portátil no Windows — uso interno

Depois de baixar o ZIP da origem interna autorizada, **desbloqueie o ZIP antes de extrair**: botão direito no arquivo → Propriedades → Desbloquear → Aplicar. Como alternativa, use PowerShell:

```powershell
Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.7_Windows_x64_Portatil.zip'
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

Código MIT. Pesos e runtimes de terceiros mantêm suas licenças e atribuições. O asset v12 necessário ao aplicativo está em `assets/models/`; documentos internos, capturas, anotações e checkpoints de treinamento permanecem fora do repositório.

# HMI Migration Tool 4.1.14

O HMI Migration Tool prepara fundos de sinóticos para o AVEVA PI Vision. Processa os documentos localmente, retira indicações dinâmicas confirmadas e preserva as unidades, os identificadores e os contornos.

O editor mostra o efeito de cada escolha sobre o elemento destacado. O pipeline 42 bloqueia a exportação ao confirmar perda de limites de alarme, unidades, contornos ou pixels protegidos. O PNG deve corresponder aos pixels RGB da prévia aprovada. Revalide o lote ao abrir uma sessão de uma versão anterior. Consulte as [notas da versão](docs/RELEASE_4.1.14.md), os [critérios de verificação](docs/QA_4.1.14.md), a [cobertura do OCR](docs/COBERTURA_OCR.md) e o [fluxo de revisão e exportação](docs/REVISAO_E_EXPORTACAO.md).

A [varredura do pipeline 28](docs/VARREDURA_PIPELINE_28.md) explica os critérios de preservação de linhas e de revisão de contadores e barras de nível.

A [verificação do pipeline 27](docs/REMEDIACAO_PIPELINE_27.md) descreve como conferir o recorte sugerido, o relatório de inspeção e as pendências. As associações aceitam PV e SP por leitura. O novo tamanho de 1908 × 1032 px é opcional.

[![CI Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml/badge.svg)](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml)

Aplicativo desktop Rust para preparar fundos raster de displays industriais para PI Vision. Processamento local, sessões de revisão e inventário de tags. Veja [estado e validação](docs/ESTADO_ATUAL.md) e [correções dos 21 achados](docs/CORRECOES_AUDITORIA_4.1.3.md).

## Fluxo

**Selecionar telas → Delimitar → Revisar → Exportar.** Adicionar arquivos abre todos os formatos aceitos: PDF, DOCX com mídia raster e PNG/JPG/JPEG/BMP/TIF/TIFF. Uma sessão recebe um documento ou um lote de imagens. TIFF multipágina deve ser separado; WebP/GIF/EMF/WMF ficam fora do escopo.

Confirmar recortes inicia a preparação automática, com prioridade para o foco. Durante o OCR, o texto vermelho pulsa e uma barra sem animação circular mostra blocos e conferências realmente concluídos. Após o reconhecimento, Original e Normalizada aparecem em dois painéis. Resultados compatíveis são reutilizados; cancelar conserva o concluído.

A limpeza retira leituras confirmadas e os modos M, M*, SBY e DTY. **MOS, ASUO e MSUO** mantêm a sigla e a caixa em aparência neutra. A contagem regressiva e os realces ativos são retirados. As placas UCP e LCP permanecem identificadas. O aplicativo distingue indicações **L, LL, H e HH** do texto de limites fixos, legendas e unidades. Campos compostos exigem separação comprovada. As referências dos equipamentos permanecem no inventário.

A imagem normalizada, o PNG e o JPG aceitam somente branco, preto e tons de cinza. A origem continua intacta para comparação. O QA verifica as cores finais e conserva os controles de resíduos, unidades e contornos baseados na origem.

**Revisão da tela atual.** Abra **Mostrar revisão**. **Anterior** e **Próxima** percorrem as decisões da tela em foco. Confira o destaque na original e escolha **Manter na imagem** ou **Remover da imagem** quando disponível. Aguarde a nova prévia. Use **Ctrl+Z** para desfazer.

**Validação do lote.** Se aparecer **Revisar bloqueio**, abra a ocorrência indicada. Para preservar o campo inteiro, escolha **Manter na imagem**. Para retirar só o número de uma leitura composta, use **Separar valor e unidade** e confira a separação antes de remover. Quando restarem apenas avisos, consulte **Revisar avisos** ou escolha **Continuar com avisos**. Veja [Revisão e exportação](docs/REVISAO_E_EXPORTACAO.md).

A limpeza preserva sinais tracejados que cruzam caixas OCR e remove seletores comprovados da estação na faixa superior, conservando o título. Veja a [correção de contornos e navegação](docs/CORRECAO_CONTORNOS_E_NAVEGACAO_4.1.5.md).

**F1** ou **Ajuda → Guia de uso** abre o manual com índice e busca. Em **Preferências → Idioma**, escolha Português (Brasil) ou English (US) para mudar a interface e a ajuda. Passe o cursor sobre botões, ícones e campos para ver a ajuda contextual.

## Saída e fidelidade

O ZIP contém **um PNG sem perdas por tela** em `displays/` e **Tags.xlsx** na raiz. A cópia JPG de qualidade 100 vem habilitada por padrão e pode ser omitida. Ambos os formatos usam a mesma imagem final. O PNG preserva os pixels da prévia e o JPG usa compressão com perdas. O aplicativo reabre o pacote temporário e confere as imagens e a planilha antes de salvar.

O perfil padrão é **3072 × 1806 px**, com proporções preservadas. Prévia, QA, inventários e exportação compartilham a mesma geometria. O título permanece centralizado e o aplicativo aproveita faixas superiores vazias sem esticar os símbolos.

A limpeza retira BAD no campo de qualidade e preserva as letras L, LL, H e HH presentes na origem, inclusive em alarmes ativos. Preserva legendas, limites fixos, unidades e regiões protegidas. As caixas MOS, ASUO e MSUO permanecem visíveis sem o realce de ativação.

Os preenchimentos dinâmicos reconhecidos em níveis, válvulas, atuadores e campos circulares ficam claros. Contornos, graduações e textos fixos permanecem. PSD, ESD e HIPPS mantêm a identificação em preto sobre cinza claro. Nas bombas, os indicadores conservam a disposição da origem. Nas tríades reconhecidas, inclusive as espelhadas, as letras aparecem diretamente sobre o fundo.

A [versão 4.1.14 para Windows x64](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v4.1.14) oferece ZIP portátil, MSI e Setup EXE. Compare o SHA-256 do arquivo escolhido com a entrada em `SHA256SUMS.txt` antes de instalar.

`Tags.xlsx` lista as tags elegíveis pela geometria final, incluindo identificadores literais que não correspondem ao padrão de normalização. Para cada ocorrência, registra a leitura original, a unidade quando a associação é inequívoca, as coordenadas normalizadas e em pixels e os nomes das imagens exportadas. A coluna JPG fica vazia quando essa cópia é omitida. A leitura original permanece na planilha após sua retirada da imagem. Associações ambíguas ficam vazias para revisão. O inventário de **edição da revisão** em CSV/XLSX/JSON continua como ação secundária e não substitui a planilha automática. Veja [templates e schema 2](templates/README.md).

O OCR usa PaddleOCR PP-OCRv6 Tiny/Small, texto PDF quando disponível, tiles e confirmação local. O modelo **v12 de preenchimentos neutros** está incorporado ao executável e atua automaticamente na mesma preparação usada pela prévia e exportação, conservando textos e proteções. Usa ONNX Runtime CPU, sem instalação de pesos ou controles adicionais. DirectML continua opcional para OCR, com fallback CPU. Consulte o [contrato de integração e validação](docs/INTEGRACAO_MODELO_V12.md).

A interface requer um driver com **OpenGL 2.0 ou superior**. O processamento OCR em CPU não substitui esse requisito gráfico, inclusive em VMs e sessões remotas.

## Portátil no Windows — uso interno

Depois de baixar o ZIP da origem interna autorizada, **desbloqueie o ZIP antes de extrair**: botão direito no arquivo → Propriedades → Desbloquear → Aplicar. Como alternativa, use PowerShell:

```powershell
Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.14_Windows_x64_Portatil.zip'
```

Extraia todo o pacote, execute **`Desbloquear.cmd`** por duplo clique e depois abra `HMI_Migration_Tool.exe`. O script remove a marca de download dos arquivos da própria pasta e subpastas, informa falhas e retorna código diferente de zero se algum arquivo não puder ser processado. Se o Actions entregar um ZIP externo contendo o `Portatil.zip`, desbloqueie cada ZIP antes da respectiva extração.

O MOTW (`Zone.Identifier`) é aplicado no computador de destino durante o download; removê-lo no runner não evita a marca no próximo download. `Unblock-File` remove esse fluxo, conforme a [documentação da Microsoft](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/unblock-file?view=powershell-5.1). O wrapper usa `ExecutionPolicy Bypass` somente no processo iniciado, sem alterar políticas globais, registro ou GPO.

Também é possível obter o pacote com [`gh release download v4.1.14`](https://cli.github.com/manual/gh_release_download) ou distribuí-lo por compartilhamento interno ou Intune conforme a política da organização. Veja o [guia do portátil](LEIA-ME.md#desbloqueio-do-pacote-no-windows) para o procedimento completo. O desbloqueio não assina o executável nem substitui regras de segurança corporativas.

MSI e Setup EXE instalam o aplicativo para o usuário atual. Consulte [Instaladores Windows](docs/INSTALADORES_WINDOWS.md) e o [fluxo de verificação local](docs/RELEASE_LOCAL_WINDOWS.md).


## Desenvolvimento e documentação

Windows 10/11 x64, Rust 1.99.1 e Python 3.11+. `python tools/fetch_assets.py` provisiona os assets; `tools/build.ps1` valida; `python tools/package.py` compila e empacota. O CI mantém fmt, Clippy, testes Rust/Python, aceitação OCR real, audit, deny, neutralidade, portátil e instalação/desinstalação MSI/Setup. As ferramentas de pesquisa e os drivers gráficos usados somente nos testes ficam fora do pacote distribuído.

- [Guia de uso](docs/GUIA_DE_USO.md)
- [User guide — English](docs/USER_GUIDE.md)
- [Manual do portátil](LEIA-ME.md)
- [Estado atual e limites](docs/ESTADO_ATUAL.md)
- [Correções A01–A21](docs/CORRECOES_AUDITORIA_4.1.3.md)
- [Histórico](CHANGELOG.md)

Código MIT. Pesos e runtimes de terceiros mantêm suas licenças e atribuições. O asset v12 necessário ao aplicativo está em `assets/models/`; documentos internos, capturas, anotações e checkpoints de treinamento permanecem fora do repositório.

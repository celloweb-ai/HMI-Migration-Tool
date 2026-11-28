# PI Vision Display Extractor & Upscaler 2.5.0

Aplicativo desktop nativo Rust, com interface Português-BR e English-US, para Windows 10/11 x64. Implementado a partir do anexo cujo conteúdo está identificado como especificação técnica v2.1. Os arquivos do HMI Migration Studio antigo foram removidos na reorganização da pasta de trabalho da versão 2.5.0.

## Abrir

Extraia **todo** o pacote portátil e execute `PI_Vision_Extractor.exe`. Mantenha `pdfium.dll` ao lado do executável. Não exige Python, Word, Acrobat, conta ou conexão de rede. O OCR usa os idiomas de reconhecimento instalados no Windows, preferindo inglês. Se o OCR não estiver disponível, a interface permite criar caixas e concluir a revisão manualmente.

Clique em **Abrir demonstração** para experimentar com um desenho fictício.

## Idioma, tema e janela inicial — 2.3.0

Na inicialização, uma janela apresenta o ícone do app, nome, versão, desenvolvedor **Marcus Vasconcellos** e bibliotecas utilizadas. Clique em **Fechar / Close** para continuar. O botão **Sobre / About** na barra superior reabre essa janela a qualquer momento.

Os seletores **Idioma / Language** e **Tema / Theme** ficam tanto na barra superior quanto na janela inicial. Há suporte a **Português (Brasil) · pt-BR**, **English (US) · en-US**, **Claro / Light** e **Escuro / Dark**. A mudança é imediata e persiste na próxima abertura. As preferências são gravadas em `%LOCALAPPDATA%/PI Vision Display Extractor/preferences.json`; não dependem da sessão `.pivision`. O idioma da interface não muda o OCR, os textos originais, os nomes dos arquivos exportados ou as colunas das planilhas. Diálogos nativos seguem o idioma do Windows.

O novo ícone é um desenho vetorial original: tela industrial em azul-petróleo com traçado verde e ponto âmbar. Está integrado ao popup, cabeçalho, janela e executável portátil. O pacote inclui um ICO de múltiplos tamanhos para atalhos. O inventário completo de dependências e licenças está em `THIRD_PARTY.md` e `licenses/`; o popup apresenta as bibliotecas principais.

Validação da 2.3.0: 20 testes Rust e 17 verificações do executável portátil aprovados. Nove capturas reais cobrem as duas línguas, os dois temas, o popup e as quatro etapas, sem avisos nessa execução. Os oito recursos de ícone incorporados ao EXE foram comparados com o ICO original. Os testes de preferências cobrem gravação, substituição, leitura e rejeição de JSON corrompido. O modo `--ui-smoke pasta` gera as capturas e fecha automaticamente; não grava preferências pessoais.

## Operação

1. **Selecionar telas:** adicione PDF, DOCX ou JPG, inclusive misturados. PNG/BMP/TIFF também são aceitos. Marque miniaturas ou informe `1,3,5-12`. O intervalo corresponde à posição global na fila; no DOCX os itens são imagens incorporadas, na ordem do documento, não páginas do Word. O filtro busca nomes; não é um classificador automático de sinóticos.
2. **Delimitar display:** arraste sobre a folha para definir o recorte. Use detecção de moldura, coordenadas percentuais e cópia proporcional ao lote. A detecção é heurística e pode deixar a página inteira quando não há uma moldura clara. Confira documentos com tamanhos diferentes. Alterar o recorte invalida o OCR anterior.
3. **Configurar e revisar:** execute **Extrair tags do lote (OCR)**. O OCR lê a região original, antes da limpeza. A tabela recolhível mostra tags, unidades, valores e coordenadas originais. Escolha fundo, HEX/conta-gotas, unidades, redução de ruído e inclinação. O controle de unidades reutiliza as caixas já reconhecidas. Compare os painéis **ORIGINAL** e **NORMALIZADA**, ambos completos e com proporção preservada. Cada painel tem zoom independente por **+ / −** ou **Ctrl + roda**, **Ajustar** para exibição integral e botão de ampliação. Na normalizada ampliada, arraste ou use as barras para navegar. As caixas são editadas no original completo e representam tag, rótulo, valor, unidade ou proteção. Clique para editar classificação/texto; arraste para adicionar uma caixa. Corrija identificadores de OCR e aprove a revisão de cada tela. **Salvar lista de tags** exporta TXT ou Excel separadamente.
4. **Exportar ZIP:** escolha Full HD, QHD ou 4K e qualidade 92–95%. Escolha JPG compacto, PNG sem perdas ou ambos. O ZIP contém imagens, TXT UTF-8, Excel com `Resumo_Unico` e `Detalhado_Por_Tela`, manifest e instruções. A exportação executa OCR nas telas ainda não analisadas. Revise antes para controlar a limpeza. Cancelar interrompe nos checkpoints entre etapas/telas; a chamada de OCR em andamento precisa retornar.

## Comparação e conversão de múltiplas telas — 2.5.0

Na revisão, **Visualização** permite alternar entre **Dois painéis** e **Comparação**. A comparação mantém a tela anterior com o deslizador: original do recorte à esquerda e normalizada à direita, alinhadas. Leve-o a uma extremidade para ver integralmente uma das imagens. O zoom é compartilhado nesse modo. A edição de caixas é feita sobre a parte original visível; o modo de dois painéis continua disponível para inspeção independente.

Na exportação, **LOTE DE EXPORTAÇÃO** lista todas as telas importadas. Marque as desejadas ou use **Selecionar todas**; o botão informa a quantidade que será convertida em **um único ZIP**. A tela aberta na revisão não restringe o lote. O resultado mostra quantas foram solicitadas, exportadas e não exportadas. Em caso de resultado parcial, confira os avisos por arquivo e o `manifest.json`.

No modo **JPG + PNG**, uma tela cujo JPG exceda 2 MB continua sendo exportada em PNG sem perdas, com aviso sobre o JPG omitido. No modo **JPG compacto**, o limite de 2 MB continua sendo aplicado; use PNG ou reduza a resolução para entradas que excedam esse limite.

Validação da 2.5.0: 24 testes Rust e 18 verificações do executável aprovados. O teste do worker importou sete telas de quatro arquivos (PDF de três páginas, DOCX com duas imagens, JPG e PNG), exportou as sete juntas e depois somente duas selecionadas. Com uma origem ausente, exportou sete de oito e informou uma falha. Um teste de JPG acima de 2 MB preservou o PNG sem alterar seus pixels. No PDF de avaliação com 295 páginas, as páginas 171–175 foram convertidas juntas para JPG Full HD, sem falhas ou avisos, com 108 tags únicas. As imagens e o conteúdo do PDF de avaliação permanecem apenas nas evidências locais.

A ação **Exportar N telas** também fica fixa no rodapé; o resumo da exportação permite rolagem em janelas pequenas. As 19 capturas de interface incluem os dois modos de revisão, extremos do comparador, zoom, lote com três telas e aviso de exportação parcial. A pasta superior foi reduzida ao novo projeto Rust, ao atalho de abertura e a um README. O cache Rust de desenvolvimento foi preservado em `.dev/cargo-home`, ignorado pelo Git.

`Ctrl+O`: adicionar arquivos; `Ctrl+S`: salvar sessão; `Ctrl+Z`: desfazer; `Ctrl+roda`: zoom. Use as barras de rolagem para navegar na imagem ampliada. Uma sessão `.pivision` guarda os caminhos de origem e as configurações, sem incorporar os documentos; mantenha esses arquivos disponíveis. As últimas 20 alterações estruturais/configurações podem ser desfeitas, incluindo a seleção de valores numéricos. Seleção de páginas e navegação não têm histórico individual.

## Selecionar valores e comparar imagens — 2.4.0

Na etapa **Delimitar display**, clique em **Reconhecer valores do lote (OCR)**. A lista **VALORES NUMÉRICOS** mostra os valores reconhecidos da tela atual dentro do recorte. **Selecionar todos** marca todos para remoção; **Nenhum** preserva todos os números. Também é possível marcar/desmarcar cada valor. Os números são removidos por padrão, mantendo o comportamento das sessões anteriores. Estados textuais continuam com a classificação própria do OCR e podem ser editados na revisão.

Ao selecionar uma linha, a caixa correspondente é destacada no original. Use **Marcar valor** para desenhar uma máscara que o OCR não encontrou, **Preservar área** para proteger uma região e **Recortar display** para voltar ao recorte. O editor permite mudar texto, classificação e **Remover este valor**. As decisões são armazenadas na sessão e preservadas ao executar novamente OCR, inclusive na exportação. Alterar o recorte mantém decisões manuais em coordenadas da origem e invalida apenas o reconhecimento automático anterior.

Na etapa seguinte, o painel original mostra a página/imagem de origem inteira. O painel normalizado mostra todo o resultado do recorte e processamento. Os painéis ajustam cada imagem separadamente; não há comparador que esconda metades. O zoom é indicado em relação aos pixels da prévia; **Ajustar** restaura o enquadramento integral e acompanha redimensionamentos. O botão de ampliação abre uma janela de inspeção; **Fechar** ou **Esc** retorna à comparação. Ampliar a prévia não altera a resolução dos arquivos exportados.

Validação da 2.4.0: 23 testes Rust, 18 verificações do executável portátil e 13 capturas reais da interface aprovados. As capturas cobrem comparação integral, zoom independente, janela ampliada e lista numérica no tamanho mínimo. O autoteste exporta PNG após executar novo OCR e compara todos os pixels com o resultado que preserva o valor desmarcado. Uma leitura independente com Pillow confirmou o valor 14.85 preservado, saída RGB Full HD com perfil sRGB e diferença localizada em 3.003 pixels na demonstração. Esses resultados validam a fixture incluída; a identificação de valores em outros documentos depende do OCR e da revisão do usuário.

## Imagens e dados

O motor processa uma tela por vez e grava diretamente no ZIP. O JPG é RGB com perfil ICC sRGB, canvas 16:9, proporção preservada e padding. O codificador tenta qualidade de 95/94/93 até 92, conforme o limite configurado. Imagens que ainda atingem 2.000.000 bytes são omitidas com aviso; não se reduz silenciosamente a qualidade abaixo de 92. Escolha uma resolução menor, redução de ruído ou o modo PNG sem perdas. PNG não tem o limite de 2 MB do JPG e mantém os pixels da imagem processada sem perdas de codificação.

Falhas individuais são registradas e o lote continua. Se todas as telas falharem, nenhum ZIP final é publicado. O destino não é sobrescrito; escolha um nome novo. Um `.zip.partial` já existente é preservado. A publicação final usa renomeação sem substituição no Windows.

Tags são hipóteses do OCR e precisam de conferência. O programa não inventa destinos PI Point/AF e não consulta nem publica no PI Vision. A planilha armazena coordenadas normalizadas **na imagem/página original**, antes de recorte, deskew e padding. A troca de fundo transfere a cobertura dos traços neutros, preservando diferenças de cinza em vez de apagá-las por um limiar amplo; cores e linhas devem ser conferidas visualmente. As áreas removidas são preenchidas com cor de fundo ou amostragem local; não há inpainting estrutural.

## Cobertura e limites

| Requisito do anexo | Entrega |
|---|---|
| RF-01 | PDF via PDFium; imagens raster do DOCX sem Office; JPG em lote/drag-and-drop |
| RF-02 | Grade virtualizada, cache LRU de até 40 miniaturas, seleção/intervalo e zoom |
| RF-03 | Recorte manual, proporção 16:9 opcional, heurística de moldura e cópia proporcional |
| RF-04/05 | OCR Windows sobre o original; normalização/deduplicação; TXT e Excel com duas abas |
| RF-06/07 | Máscaras de valores/estados, revisão/proteção e controle de unidades sem repetir OCR |
| RF-08 | Original, cinza, dark, preto, branco, RGB, HEX e conta-gotas |
| RF-09 | Deskew informado pelo OCR ou ajustado manualmente, filtro bilateral, rotação bicúbica, Lanczos3 SIMD e nitidez adaptativa; cobertura parcial |
| RF-10 | JPG com ICC sRGB, Full HD/QHD/4K, qualidade 92–95, limite de 2 MB e ZIP em streaming |

**Não incluídos nesta versão:** execução ONNX/Real-ESRGAN/LaMa, aceleração DirectML/Vulkan/CUDA, redesenho automático de tubulações/fontes ou reconstrução vetorial. O fallback determinístico de CPU funciona sem modelos. A paleta neutra se inspira no anexo; não é certificação ISA-101/EEMUA. Não há garantia automática de remover 100% das leituras ou preservar 100% dos rótulos em todo scan: revise máscaras e tags.

Limites: arquivos de entrada até 512 MiB; imagens até 36 milhões de pixels; membro de DOCX até 80 MiB; até 20.000 membros ZIP; render PDF de exportação até 600 DPI (opcional), limitado a 9.000 pixels por lado/36 MP; prévias e miniaturas mantêm limites menores. Miniaturas de 260 px são calculadas para itens visíveis e uma linha adjacente em cada direção. Os modelos de OCR pertencem ao Windows e são liberados após cada reconhecimento. Sessões limitadas a 50 MiB na abertura pela interface.

## Qualidade de imagem — 2.2.0

O processamento incorpora `imageproc` (MIT) para filtro bilateral e rotação bicúbica, e `fast_image_resize` (MIT/Apache-2.0) para Lanczos3 com detecção de SIMD. `image` fornece leitura, codificação e perfil ICC; PDFium renderiza o conteúdo PDF. As bibliotecas e licenças estão inventariadas no pacote. Não há dependência de Python ou de downloads no uso do aplicativo.

O filtro bilateral substitui a mediana: reduz pequenas oscilações em áreas homogêneas e preserva bordas e linhas finas. A troca de fundo conserva traços cinza que antes podiam desaparecer. A nitidez é aplicada à luminância, ignora pequenas oscilações e limita o ganho nas bordas para conter halos; o controle **Detalhe** ajusta sua intensidade. A prévia mostra essa nitidez, mas a resolução final e a renderização PDF de alta qualidade são aplicadas na exportação.

**PNG sem perdas** preserva exatamente os pixels processados, inclusive textos pequenos e linhas coloridas. **JPG compacto** mantém o limite de 2 MB e qualidade mínima 92; o padrão agora é 95. **JPG + PNG** inclui os dois formatos. Se o JPG ainda exceder o limite no modo combinado, selecione PNG sem perdas para exportar essa tela. Todos os formatos são RGB com perfil ICC sRGB. PNGs podem ser maiores e não seguem o limite de 2 MB.

A renderização em maior DPI ajuda conteúdo vetorial e evita perdas por amostragem; uma captura raster de baixa resolução continua limitada aos detalhes presentes na origem. Não há reconstrução generativa ou certificação automática de fidelidade. Sessões anteriores recebem os novos parâmetros padrão e continuam usando JPG até que outro formato seja selecionado.

Validação da 2.2.0: 16 testes Rust e 17 verificações no executável aprovados. Os testes incluem traços cinza fracos, tubulações de um pixel, redução de ruído, limite de halos, compatibilidade de sessões e igualdade de todos os pixels do PNG após decodificação. Uma verificação independente com Pillow confirmou RGB, perfil ICC sRGB, JPG 4:4:4 e saídas Full HD/4K. Os algoritmos foram comparados visualmente em uma tela do PDF de avaliação; não se trata de uma garantia automática sobre qualquer sinótico.

## Correção de navegação PDF — 2.1.1

O PDFium é inicializado uma única vez por processo. Até dois PDFs abertos são mantidos por thread de processamento, reutilizando a estrutura já interpretada entre páginas. Ao rolar, a fila antiga de miniaturas é substituída pela área atual; ações do usuário têm prioridade. A imagem original da prévia também é reaproveitada ao trocar fundo/unidades, e a grade não solicita prévias de alta resolução.

Miniaturas prontas são salvas em `%LOCALAPPDATA%/PI Vision Display Extractor/cache/thumbnails-v2`, com limite de 256 MiB/5.000 arquivos e descarte dos mais antigos. O cache distingue caminho, página/figura, tamanho e data de alteração da origem. Ao voltar além das 40 texturas mantidas em memória, a miniatura é lida do disco, sem renderizar novamente o PDF. As texturas visíveis são protegidas contra descarte; em janelas muito grandes, o limite de memória acompanha a quantidade de cartões visíveis.

Avisos iguais são agrupados. O erro Windows 32 significa arquivo temporariamente em uso, e não prova corrupção da DLL. O painel permite tentar novamente miniaturas que falharam e limpar avisos antigos. O empacotamento usa uma pasta por versão e evita regravar uma DLL idêntica, preservando a versão que estiver aberta.

Validação da 2.1.1: 12 testes Rust aprovados. Em um PDF industrial de 295 páginas, a leitura inicial do índice levou 29,9 ms; gerar as primeiras 80 miniaturas levou 2,64 s e percorrê-las novamente em ordem inversa levou 0,27 s, com 80 acertos no cache, zero novas renderizações e zero reaberturas do documento durante a navegação. Medição do motor otimizado, sem a interface; os tempos variam com máquina e documento.

Para medir o cache sem incluir o documento no relatório, execute `PI_Vision_Extractor.exe --benchmark-pdf arquivo.pdf evidence\benchmark-novo`. O relatório `benchmark.json` informa até 80 páginas, tempos de primeira passagem/retorno, cache hits, reaberturas e renderizações adicionais. O caminho e o conteúdo do PDF não são gravados nesse relatório.

As metas de RAM <80 MB em repouso, pico <600 MB, seleção <50 ms e consumo de CPU próximo de zero não constituem garantias em todas as máquinas. A GUI solicita repintura por eventos; o renderer/driver e o OCR afetam o consumo. Os testes incluem medições e fixtures, mas não substituem benchmark com manuais industriais extensos ou Windows 10 em máquina limpa. Não foi realizada importação em uma instalação AVEVA PI Vision.

## Compilar e validar

Rust estável com Edition 2021 e um toolchain x64 Windows. `Cargo.lock` fixa a resolução das dependências. O primeiro build baixa crates; o app distribuído funciona offline.

```powershell
cargo test --locked
cargo build --release --locked
# pdfium.dll deve estar em runtime/ ou ao lado do executável.
$p = Start-Process .\target\release\pi-vision-extractor.exe -ArgumentList '--self-test','evidence\nova-execucao' -Wait -PassThru -WindowStyle Hidden
$p.ExitCode
```

O autoteste cobre PDF, JPG, DOCX, OCR real, ZIP/Excel/TXT, sRGB, Full HD e 4K, falha isolada, cancelamento e preservação de colisões. Use uma pasta de evidência nova. Resultados ficam em `self-test.json` ou `self-test-error.txt`. O script `tools/package.py` monta o pacote portátil com licenças e SHA-256; usa Python somente no desenvolvimento. O bundle inclui PDFium build 7616 com licenças de terceiros. As bibliotecas Rust são distribuídas conforme as licenças documentadas em `licenses/`.

Validação da entrega original (2.1.0): sete testes Rust aprovados e 14 verificações no autoteste do executável otimizado. Uma segunda leitura com Pillow/openpyxl confirmou os JPGs Full HD e 4K, perfil ICC e as duas abas do Excel. Na demonstração fictícia, os JPGs ficaram em 201.712 e 479.821 bytes; pico de working set do autoteste aproximadamente 269 MiB. Esses resultados correspondem à fixture incluída, não a um benchmark de documentos industriais arbitrários. O OCR reconheceu um identificador visual como `CV-201` em vez de `V-201`, demonstrando a necessidade de revisar a tabela antes da entrega.

Arquitetura: `model.rs` (contratos), `ingest.rs` (fontes/limites), `ocr.rs` (reconhecimento/classificação), `processing.rs` (transformações), `export.rs` (streaming e relatórios), `worker.rs` (fila em thread separada), `app.rs` (GUI) e `validation.rs` (autoteste).

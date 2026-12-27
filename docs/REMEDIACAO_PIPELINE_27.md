# Verificação do pipeline 27

Esta revisão parte do commit `59b3e7d0c811f51256f645f4fd403add399a8ecd`, versão de referência 4.1.7. O formato de sessão e a identidade de processamento passam para 27. A revisão das regras de reconhecimento passa para v26. Os pesos do modelo de preenchimentos v12 e o Cargo.lock permanecem os da base. Este documento descreve mudanças locais em validação. O [guia de revisão](REVISAO_E_EXPORTACAO.md) cobre a interface e a CLI.

## Contratos de processamento

- Uma análise parcial ou cancelada não promove o estado de OCR completo. A origem precisa continuar disponível. O reaproveitamento depende da origem, do recorte e da identidade do reconhecimento. A preparação também observa o modelo e as decisões aplicadas.
- Em um PDF híbrido, a linha lida no raster só é descartada como duplicata de várias palavras nativas se a sequência completa, a ordem espacial e a geometria coincidirem. Uma divergência de valor, grafia ou posição mantém a leitura para análise.
- Antes de remover pixels, o render obtém a referência da imagem de entrada no recorte efetivo. A delimitação escolhida pelo usuário prevalece. O corte automático é vetado quando invade proteção explícita. O título não autoriza apagar uma faixa inteira.
- O componente cromático é avaliado antes da conversão para cinza. A confirmação identifica o conjunto de pixels, o motivo, a geometria, a origem e sua versão. O suporte de reamostragem é aplicado depois desse exame. A verificação de linhas cobre trechos cromáticos retos entre duas partes neutras preservadas. Ela não inventa conexões ausentes nem prova a topologia completa.
- Uma descrição, um limite estático e um identificador permanecem visíveis. Um estado comprovado em campo próprio e uma leitura separada da unidade seguem a política de limpeza. Confirme a função de MOS, seletores, limites, indicações futuras e marcas de alarme no perfil do projeto. Não há autorização para remover todas as ocorrências de uma sigla. O tema escuro proposto e os novos símbolos de engenharia exigem referências aprovadas.
- Em uma caixa MOS confirmada, a linha de alarme vizinha pode cobrir a borda superior. O conversor identifica a base e as duas laterais contínuas na fonte, verifica se uma faixa colorida estreita atravessa todo o topo e preserva o retângulo delimitado por essas laterais. O trecho externo do alarme fica fora da proteção. Essa regra não fecha contornos abertos nem decide o estado operacional da placa.
- Para os modos adjacentes a campos, a repetição da mesma leitura em blocos de OCR sobrepostos não constitui confirmação independente. A validação de M, M* e A* requer contexto de campo. O programa preserva os limites fixos e mantém candidatas ambíguas para revisão. A associação de um limite a uma leitura e as distâncias de texto em relação à altura dos glifos consideram as dimensões da imagem.
- O lote é verificado no início e no fim da exportação revisada. O PNG, as referências da planilha e o JPG opcional usam a mesma geometria. A aprovação registra uma impressão digital do conteúdo. Essa verificação de consistência não estabelece a identidade de quem aprovou.

## Conferir uma página

Execute `HMI_Migration_Tool.exe --inspect pasta-nova arquivo.pivision` com uma sessão preparada para a ocorrência. A inspeção grava dados da fonte e imagens que exigem a mesma proteção de acesso do original. Use uma pasta local privada fora do repositório.

- `quality.json` registra a transformação, a caixa de recorte e as pendências por UID. Para PDFs, `pdf_render` compara a figura, quando identificável, com a página renderizada. O programa pede 600 dpi, com limites de 16.000 px por lado e 36 milhões de pixels. O PDFium rasteriza a página no tamanho admitido. O ajuste de escala posterior aparece na lista de filtros. O bitmap incorporado pode ter muito menos informação.
- Compare `comparison-original.png` e `normalized.png` no mesmo espaço. Use `original-crop.png` para verificar se o enquadramento retirou algum cabeçalho ou identificador. A comparação com `values-preserved.png` mede o efeito do controle de valores.
- A auditoria de placas invertidas usa o campo ao lado de uma unidade conhecida. Ela localiza tinta mesmo quando o número está ausente do OCR. Esse achado não autoriza remoção. Os limites de amostragem permanecem bloqueantes.
- Se um preenchimento exceder o limite, o lote de edições do modelo é descartado. A prévia fica disponível para revisão. Até 256 localizações são registradas com a contagem total. A aprovação permanece bloqueada. A inspeção retorna erro também quando há uma pendência regional. `inspection_passed` registra o resultado combinado.
- Uma inspeção aprovada ainda requer revisão humana, validação do lote, exportação e conferência do ZIP. O executável de diagnóstico não comprova o comportamento dos instaladores nem a compatibilidade com o destino.

## Exercícios locais

Use o Rust 1.99.1 e instale os ativos pelo manifesto do repositório. Em uma máquina Windows x64 isolada, use PowerShell 7, Python 3.11 ou superior, o compilador MSVC, o componente de redistribuição x64 do Visual Studio 2022 e o SDK .NET. Instale as dependências de teste indicadas no [guia de treinamento](../tools/model_training/README.md). O script completo instala as ferramentas de auditoria e executa o teste de instalação e desinstalação. Não use uma estação de produção.

```powershell
pwsh -NoProfile -File tools/verify_release_local.ps1 -Baseline
pwsh -NoProfile -File tools/verify_release_local.ps1
```

Cada execução cria uma pasta isolada em `evidence`. O modo `-Baseline` omite empacotamento, instaladores e auditorias de dependência. `-OfflineAssets` pressupõe que os ativos já estejam presentes. Os demais passos podem precisar da rede. Examine o manifesto, cada saída, os testes ignorados e a lista de verificações pendentes. O estado de êxito indica apenas a conclusão dos comandos escolhidos.

O empacotador obtém o caminho do binário no relatório de artefatos do Cargo. Os hashes anterior e posterior à incorporação do ícone são registrados em `build.json`. Os dois runtimes ONNX usam as quatro bibliotecas de C++ incluídas pelo empacotador. A seleção exige um único conjunto x64 completo, verifica as assinaturas locais e registra as versões e os hashes em `vc-runtime.json`. Verifique o direito de redistribuição aplicável à instalação licenciada antes de publicar. O empacotador não coleta DLLs avulsas da pasta do sistema.

No Linux, o diagnóstico usa `--features eframe/x11` com a mesma resolução de dependências. Os testes que abrem modelos e documentos exigem bibliotecas nativas compatíveis no diretório isolado do teste. Preserve intactos os arquivos Windows do repositório. Paridade com Windows, fallback gráfico, DirectML, MSI, Setup, validação no PI Vision e a revisão do lote integral são verificações independentes.

## Critérios para uma decisão de implantação

Preserve em armazenamento privado os casos de referência, o conjunto reservado, os recortes e as anotações independentes das regiões para retirar ou preservar. Registre por ocorrência a imagem de origem, a transformação, as máscaras, a saída final, o papel de cada campo e as conexões esperadas. Confira valores remanescentes, remoção indevida, conflito, perda de conectividade, artefato de preenchimento, falso bloqueio e falso aceite separadamente. Conserve os casos que falharam. Compare as imagens e abra a planilha no consumidor real. A adoção continua condicionada ao conjunto elegível completo, às aprovações de engenharia e à homologação no destino.

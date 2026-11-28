# PI Vision Display Extractor & Upscaler

Aplicativo **Rust para Windows 10/11 x64**, com interface Português-BR e English-US, para preparar planos de fundo industriais para o AVEVA PI Vision. Funciona offline, sem Python, Word ou Acrobat no computador de destino.

## Funcionalidades

- Seleção de idioma e tema claro/escuro, com preferências salvas automaticamente.
- Janela de apresentação na abertura com ícone, versão, desenvolvedor e bibliotecas; acesso posterior pelo botão **Sobre / About**.
- Ícone vetorial original, com versões de 16 a 256 px incorporadas ao executável portátil do Windows.
- Importação em lote de PDF, DOCX e JPG; suporte adicional a PNG, BMP e TIFF.
- Miniaturas virtualizadas, seleção por intervalo e recorte manual ou heurístico.
- Navegação com documento PDF reutilizado, fila por área visível e cache local persistente de miniaturas (256 MiB).
- OCR nativo do Windows sobre a imagem original, com revisão de tags e máscaras.
- Remoção de valores/estados, controle de unidades, proteção de regiões e comparação antes/depois.
- Fundo com preservação de traços cinza, redução de ruído bilateral, rotação bicúbica e nitidez adaptativa ajustável.
- Renderização PDF até 600 DPI e redução Lanczos3 com SIMD na exportação.
- ZIP com JPG e/ou PNG sem perdas em Full HD/QHD/4K, lista TXT e Excel com duas abas.
- Sessões de revisão e exportação em streaming com tratamento de falhas individuais.
- Original e normalizada em dois painéis completos, com zoom independente, ajuste integral e janela ampliada.
- Lista de valores numéricos na etapa de recorte, com seleção individual ou todos/nenhum para remover ou preservar.
- Revisão alternável entre **Dois painéis** e **Comparação**, com deslizador e zoom.
- Exportação de todas as telas marcadas em um único ZIP, com seleção do lote e contagem de sucessos/falhas.

O OCR depende de um idioma de reconhecimento instalado no Windows. Os resultados precisam de revisão. Esta versão usa CPU; **não inclui ONNX, Real-ESRGAN, LaMa nem redesenho automático**.

Para obter maior fidelidade nos textos pequenos e nas linhas, selecione **PNG sem perdas** na etapa de exportação. O processamento usa as bibliotecas open source [imageproc](https://github.com/image-rs/imageproc), [fast_image_resize](https://github.com/Cykooz/fast_image_resize), [image](https://github.com/image-rs/image) e PDFium. As licenças dos componentes acompanham o pacote portátil.

## Compilar no Windows

Instale um toolchain Rust estável x64 para Windows e execute na raiz do repositório:

```powershell
if (Test-Path .dev/cargo-home) { $env:CARGO_HOME = (Resolve-Path .dev/cargo-home).Path }
cargo test --locked
cargo build --release --locked
.\target\release\pi-vision-extractor.exe
```

`runtime/pdfium.dll` e suas licenças estão incluídos para desenvolvimento. Na distribuição portátil, a DLL deve acompanhar o executável.

## Criar o pacote portátil

Python é necessário apenas para o script de empacotamento:

```powershell
python tools/package.py
```

O resultado fica em `release/`, com executável, DLL, documentação, licenças e hashes SHA-256. O empacotamento no Windows incorpora o ícone com as [APIs de recursos do Windows](https://learn.microsoft.com/en-us/windows/win32/menurc/adding-deleting-and-replacing-resources). O SVG original fica em `assets/app-icon.svg`; `tools/create_icon.py` regenera PNG/ICO usando PySide6 e Pillow apenas no desenvolvimento.

## Idioma, aparência e apresentação

Use **Idioma / Language** e **Tema / Theme** na barra superior ou no popup inicial. Escolha **Português (Brasil) · pt-BR** ou **English (US) · en-US**, e **Claro / Light** ou **Escuro / Dark**. A alteração aparece imediatamente e fica em `%LOCALAPPDATA%/PI Vision Display Extractor/preferences.json`, independentemente da sessão de documentos. O idioma da interface não altera os identificadores extraídos, os documentos nem o idioma do OCR.

A apresentação aparece em toda inicialização. **Fechar / Close** libera a interface; **Sobre / About** reabre a mesma janela. Desenvolvedor: **Marcus Vasconcellos**. O popup lista as bibliotecas principais; o inventário completo e as licenças acompanham o pacote em `THIRD_PARTY.md` e `licenses/`.

## Validar o executável

Use uma pasta de evidências nova em cada execução:

```powershell
$p = Start-Process .\target\release\pi-vision-extractor.exe -ArgumentList '--self-test','evidence\minha-execucao' -Wait -PassThru -WindowStyle Hidden
$p.ExitCode
```

O autoteste verifica PDF, DOCX, JPG, OCR, Excel/TXT, perfil sRGB, exportação Full HD/4K, cancelamento e preservação de arquivos existentes. A entrega original passou em sete testes Rust e 14 verificações do executável.

`PI_Vision_Extractor.exe --ui-smoke evidence\interface` captura 19 telas reais nas duas línguas e nos dois temas, incluindo popup, quatro etapas, zoom, comparação, resultado parcial e tamanho mínimo, e fecha ao concluir. Esse modo usa a demonstração incluída com OCR e não grava as preferências do usuário.

`PI_Vision_Extractor.exe --batch-check evidence\lote` testa o worker da interface com sete telas de PDF/DOCX/JPG/PNG, seleção de duas, uma falha isolada e JPG grande com PNG preservado. Um terceiro argumento opcional aceita um PDF local para testar até cinco páginas em lote. Use uma pasta de evidências nova; fontes e resultados permanecem locais.

Consulte o [manual e a matriz de cobertura](LEIA-ME.md) para operação, limites e detalhes de implementação.

## Licença

Código do aplicativo sob [MIT](LICENSE). O PDFium e suas dependências mantêm as [licenças originais](runtime/licenses). O nome PI Vision identifica o destino dos arquivos; este projeto não é um produto oficial da AVEVA.

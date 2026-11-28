# PI Vision Display Extractor & Upscaler

Aplicativo **Rust para Windows 10/11 x64**, em português, para preparar planos de fundo industriais para o AVEVA PI Vision. Funciona offline, sem Python, Word ou Acrobat no computador de destino.

## Funcionalidades

- Importação em lote de PDF, DOCX e JPG; suporte adicional a PNG, BMP e TIFF.
- Miniaturas virtualizadas, seleção por intervalo e recorte manual ou heurístico.
- Navegação com documento PDF reutilizado, fila por área visível e cache local persistente de miniaturas (256 MiB).
- OCR nativo do Windows sobre a imagem original, com revisão de tags e máscaras.
- Remoção de valores/estados, controle de unidades, proteção de regiões e comparação antes/depois.
- Fundo com preservação de traços cinza, redução de ruído bilateral, rotação bicúbica e nitidez adaptativa ajustável.
- Renderização PDF até 600 DPI e redução Lanczos3 com SIMD na exportação.
- ZIP com JPG e/ou PNG sem perdas em Full HD/QHD/4K, lista TXT e Excel com duas abas.
- Sessões de revisão e exportação em streaming com tratamento de falhas individuais.

O OCR depende de um idioma de reconhecimento instalado no Windows. Os resultados precisam de revisão. Esta versão usa CPU; **não inclui ONNX, Real-ESRGAN, LaMa nem redesenho automático**.

Para obter maior fidelidade nos textos pequenos e nas linhas, selecione **PNG sem perdas** na etapa de exportação. O processamento usa as bibliotecas open source [imageproc](https://github.com/image-rs/imageproc), [fast_image_resize](https://github.com/Cykooz/fast_image_resize), [image](https://github.com/image-rs/image) e PDFium. As licenças dos componentes acompanham o pacote portátil.

## Compilar no Windows

Instale um toolchain Rust estável x64 para Windows e execute na raiz do repositório:

```powershell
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

O resultado fica em `release/`, com executável, DLL, documentação, licenças e hashes SHA-256.

## Validar o executável

Use uma pasta de evidências nova em cada execução:

```powershell
$p = Start-Process .\target\release\pi-vision-extractor.exe -ArgumentList '--self-test','evidence\minha-execucao' -Wait -PassThru -WindowStyle Hidden
$p.ExitCode
```

O autoteste verifica PDF, DOCX, JPG, OCR, Excel/TXT, perfil sRGB, exportação Full HD/4K, cancelamento e preservação de arquivos existentes. A entrega original passou em sete testes Rust e 14 verificações do executável.

Consulte o [manual e a matriz de cobertura](LEIA-ME.md) para operação, limites e detalhes de implementação.

## Licença

Código do aplicativo sob [MIT](LICENSE). O PDFium e suas dependências mantêm as [licenças originais](runtime/licenses). O nome PI Vision identifica o destino dos arquivos; este projeto não é um produto oficial da AVEVA.

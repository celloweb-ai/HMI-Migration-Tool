# Manutenção das dependências no Windows

O CI e a validação local completa geram `dependency-health.json` antes do
empacotamento. Para reproduzir a verificação na raiz do projeto com as versões
fixadas no CI, execute em PowerShell 7

```powershell
python -m unittest discover -s tools -p "test_dependency_health.py"
if ($LASTEXITCODE) { exit $LASTEXITCODE }
python tools/check_dependency_health.py evidence/dependency-health.json
if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo deny --locked check
if ($LASTEXITCODE) { exit $LASTEXITCODE }
```

O script chama `cargo audit --json` em uma base temporária recém-baixada.
Isso evita que arquivos de sincronização como `desktop.ini` interrompam a leitura
da base. A auditoria examina o arquivo de dependências completo. O script cruza
cada aviso de manutenção com nome e versão exatos em `cargo tree --locked`,
incluindo as dependências normais e de compilação de cada alvo de `deny.toml`.
Uma árvore de compilação pode conter ferramentas usadas apenas no computador
de build. Não se deve contar todas essas entradas como componentes do executável.

## Correções na versão 4.1.13

A revisão das seis dependências retirou as implementações sem manutenção.
Os modelos de OCR e a biblioteca nativa PDFium 7543 permanecem os mesmos.

| Componente anterior | Substituição e controle |
| --- | --- |
| `chrono` | `pdfium-render 0.9.8` com os recursos `pdfium_7543`, `image_025` e `thread_safe`. As funções opcionais de data não são necessárias para as operações de leitura. A contagem de páginas é validada antes da conversão para os índices da sessão. |
| `ttf-parser` | O adaptador local `vendor/owned_ttf_parser` mantém a interface usada por `ab_glyph` e delega o processamento a `xberg-ttf-parser 1.1.0`. A origem do adaptador está em `vendor/owned_ttf_parser/NOTICE`. |
| `paste` do crates.io | Os consumidores `tokenizers` e `rav1e` usam os nomes `paste::paste!` e `paste::item!`. A ponte local `adapters/pastey` mantém o nome de pacote `paste` no grafo e apenas reexporta essas duas macros de `pastey 0.2.4`. Nenhum código de `paste 1.0.15` permanece na compilação. |
| `accesskit_winit 0.29.2` | A cópia em `vendor/accesskit_winit` mantém o adaptador de acessibilidade do Windows e limita as funcionalidades padrão a `rwh_06`. Consulte [a alteração local e a origem](../vendor/accesskit_winit/LOCAL.md). |
| `zbus_names`, `zvariant` e `zvariant_derive` | `rfd 0.18.0` elimina a antiga cadeia de dependências de portal Linux do arquivo de versões. O Windows continua usando os diálogos nativos. |

A auditoria dos adaptadores confere a origem local e a dependência única
de cada adaptador no `Cargo.lock`. O relatório registra o nome, a versão, a
origem e o SHA-256 da implementação baixada do crates.io. Reavalie essas
pontes quando os consumidores oferecerem suporte direto às alternativas.

## Histórico das versões 4.1.11 e 4.1.12

Em 30/12/2026, a base RustSec `3231c6234` indicou seis avisos de manutenção.
Cada árvore Windows, MSVC e GNU, tinha 341 pares nome/versão, incluindo a raiz.
O relatório não indicou uma versão corrigida para os seis avisos. O arquivo
`Cargo.lock` permaneceu inalterado.

| Dependência e aviso | Alcance observado | Acompanhamento e teste após troca |
| --- | --- | --- |
| [chrono 0.4.45](https://github.com/chronotope/chrono/issues/1768) · RUSTSEC-2026-0543 | Ambos os alvos via pdfium-render 0.8.37 | Acompanhar a dependência obrigatória de pdfium-render. Conferir páginas PDF, tamanho e pixels renderizados. |
| [ttf-parser 0.25.1](https://github.com/harfbuzz/ttf-parser/issues/217) · RUSTSEC-2026-0192 | Ambos via owned_ttf_parser e ab_glyph | Conferir acentos, métricas de letras, recortes e sobreposição em ambos os idiomas. |
| [paste 1.0.15](https://github.com/dtolnay/paste) · RUSTSEC-2024-0436 | Macro de compilação nos dois alvos via tokenizers e rav1e | Rastrear oar-ocr-core e a cadeia AVIF de imageproc. Repetir OCR, decodificação e comparação de PNG. |
| [zbus_names 4.3.5, zvariant 5.15.2 e zvariant_derive 5.15.1](https://github.com/z-galaxy/zbus/issues/2043) · RUSTSEC-2026-0371, 0370 e 0372 | Ausentes das duas árvores Windows verificadas | Reexaminar após troca do backend dos diálogos ou dos alvos. Se entrarem no Windows, testar abrir e salvar arquivos. |

Para rastrear uma mudança, use por exemplo

```powershell
cargo tree --locked --target x86_64-pc-windows-msvc --edges normal,build -i paste
cargo tree --locked --target x86_64-pc-windows-msvc --edges features -i ravif
```

Na versão examinada, imageproc ativa `image/default` também pelas dependências do
OCR. Desligar apenas um recurso direto da aplicação deixaria a outra cadeia de
compilação ativa. Trocas de dependência exigem repetir a bateria da área afetada
e os testes do portátil, MSI e EXE.

## Procedimento a cada versão

O responsável pela versão compara o relatório ao anterior e verifica os itens
`REVIEW`. Qualquer aviso de falta de manutenção no arquivo de versões,
inclusive fora dos alvos Windows, interrompe a validação após a gravação do
relatório. A lista é reconstruída a cada execução. Falha de consulta, saída
ilegível, origem inesperada dos adaptadores ou erro de auditoria também
interrompem a verificação. O `cargo deny` verifica de forma independente as
licenças, fontes e dependências.

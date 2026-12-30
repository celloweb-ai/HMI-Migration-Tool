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

## Linha de base da versão 4.1.11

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
`REVIEW`, que sinalizam novos pacotes ou a entrada no Windows de pacotes antes
ausentes. A lista de avisos é reconstruída a cada execução. Resolver um aviso
não exige manter uma contagem histórica. Falha de consulta, saída ilegível ou
erro de auditoria interrompe a verificação. O gate de licenças, fontes e
dependências do `cargo deny` continua independente.

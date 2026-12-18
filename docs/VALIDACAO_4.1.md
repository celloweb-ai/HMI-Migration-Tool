# Validação — HMI Migration Tool 4.1.0

> Registro da rodada anterior. O fluxo e as decisões de produto vigentes estão em [Fluxo e fidelidade 4.1.2](FLUXO_E_FIDELIDADE_4.1.2.md) e [Guia de uso](GUIA_DE_USO.md).

Atualização: 14 de dezembro de 2026. Esta versão modifica a apresentação e a organização dos controles. Os motores de OCR, processamento, ingestão e exportação não receberam alterações nesta rodada; os resultados de desempenho da [4.0](VALIDACAO_4.0.md) são históricos, sem novo benchmark comparativo na 4.1.

## Interface

A referência visual foi a coleção [Neumorphism UI/UX](https://www.magnific.com/vectors/neumorphism-ui-ux). O app usa desenho próprio em egui, sem incorporar imagens comerciais da coleção: temas pérola/grafite, sombras suaves em direções opostas, estados selecionados rebaixados e sliders com trilho em gradiente.

Os controles globais ficam no cabeçalho; a navegação por etapas ocupa uma barra própria. Os controles de zoom e a divisória permanecem na área das imagens. A ajuda embutida acompanha a interface atual. A decoração envolve widgets nativos, preservando IDs, eventos de alteração, foco e operação por teclado.

## Verificações

- `cargo fmt --all -- --check`: aprovado.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: aprovado, sem avisos.
- `cargo test --workspace --locked`: 154 testes unitários e um teste de CLI aprovados; seis testes opcionais ignorados na execução comum.
- `cargo test --locked real_model_contract_probabilities_and_cache -- --ignored`: contrato ONNX sintético aprovado.
- `python -m unittest discover -s tools`: 15 testes aprovados, incluindo o desbloqueio MOTW real em Windows PowerShell 5.1.
- `cargo audit` e `cargo deny --locked check`: aprovados; permanecem seis avisos de manutenção sem atualização corretiva disponível, sem suprimir vulnerabilidades.
- Quatro regressões novas verificam teclado e controles desabilitados, foco/eventos de alteração de sliders, contraste das paletas e altura/espaçamento da linha dos sliders. Os textos de função atingem razão mínima de 4,5:1 nas superfícies testadas; bordas de campos e foco, 3:1. Isso não constitui certificação de acessibilidade completa.

As capturas cobrem 20 estados, incluindo os dois idiomas, temas, etapas, comparação, janela mínima e ajuda. O relatório final é vinculado ao SHA-256 do executável que o gerou e não grava preferências pessoais.

O empacotamento executa 15 verificações de OCR, exportação e renderização no executável portátil, confere DLLs, hashes, neutralidade e inclui os scripts de desbloqueio MOTW. O [workflow Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml) registra o resultado do commit publicado; o pacote oficial é compilado em MSVC no runner Windows.

## Build local e limites

No ambiente GNU local, a mistura de startup/importações de um MinGW UCRT externo com o CRT esperado pelo Rust causava falha antes da entrada do executável de testes. `tools/build.ps1` usa `-C link-self-contained=yes` somente no caminho GNU para selecionar os objetos fornecidos pelo Rust. O build MSVC, as versões das ferramentas e os perfis oficiais permanecem inalterados.

O contrato ONNX é exercitado separadamente com o fixture sintético, sem modelo treinado de cliente. Cinco testes opcionais precisam do PDF original, ausente neste checkout. Não há medição de GPU nem validação do PDF completo nesta rodada. A neutralidade cobre a árvore atual e o pacote; não elimina conteúdo de commits ou releases históricos.

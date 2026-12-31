# Adaptador de acessibilidade do Windows

O código Rust é o de accesskit_winit 0.29.2, sob Apache 2.0, distribuído no crates.io com SHA-256 `c8cfabe59d0eaca7412bfb1f70198dd31e3b0496fee7e15b066f9c36a1a140a0`. O pacote identifica o commit `5801c4a49ff9b2c9ec3f77b3c31272d0da4c5cd3`, em `platforms/winit`. A licença e os avisos originais estão preservados.

A alteração local no Cargo.toml limita os recursos padrão a `rwh_06`. O adaptador Windows continua habilitado pelo alvo e o backend opcional Unix permanece fora da resolução padrão. Removemos os exemplos e as dependências de desenvolvimento exclusivas dos exemplos. Ao atualizar egui-winit, reavalie se já permite desabilitar esses recursos diretamente e execute o teste da árvore AccessKit e a verificação de dependências.

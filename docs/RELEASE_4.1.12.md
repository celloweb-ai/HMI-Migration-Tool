# HMI Migration Tool 4.1.12

## O que mudou

- **Integridade da imagem.** A verificação final protege unidades, contornos e áreas preservadas, inclusive quando há sobreposição. Uma perda confirmada interrompe a geração do ZIP. Uma leitura inconclusiva fica identificada no relatório e impede a certificação integral.
- **Revisão guiada.** O editor mostra se o elemento foi mantido ou removido e oferece a ação que ainda pode alterar o resultado. A fila mantém o foco na tela selecionada e permite retomar a preparação após uma pausa.
- **Sessões e inventário.** A gravação detecta alterações feitas por outro editor. Se a origem mudar, o aplicativo verifica se a decisão anterior ainda pertence ao mesmo elemento. O inventário diferencia decisões manuais de ajustes do OCR.
- **Exportação.** O resumo destaca falhas de uma exportação parcial e indica quando o pacote exibido corresponde a uma configuração anterior.

## Ao atualizar

O pipeline de normalização passou para a revisão 39. Ao abrir uma sessão anterior, confira a prévia e valide novamente o lote antes de exportar.

## Windows 10 e 11 x64

Escolha apenas um dos formatos. Compare o SHA-256 do arquivo baixado com o valor em `SHA256SUMS.txt`.

- **ZIP portátil** — extraia a pasta completa e abra `HMI_Migration_Tool.exe`. Mantenha as DLLs e os modelos junto ao executável.
- **MSI** — use o Windows Installer para instalar para o usuário atual.
- **Setup EXE** — execute o assistente de instalação para o usuário atual.

Consulte o [guia de uso](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.12/docs/GUIA_DE_USO.md) e os [critérios de verificação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.12/docs/QA_4.1.12.md).

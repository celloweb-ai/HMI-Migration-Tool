# HMI Migration Tool 4.1.13

## O que mudou

- **Revisão de bloqueios** — confira o efeito de manter ou remover o elemento destacado. A seleção, a navegação pelo teclado e o desfazer acompanham a decisão atual. O aplicativo expõe os controles aos recursos de acessibilidade do Windows.
- **OCR e normalização** — a leitura de campos SP e PV distingue o valor numérico da unidade A. A limpeza preserva os contornos junto a bombas e verifica os limites L, LL, H e HH na imagem final.
- **Exportação** — a verificação compara os pixels RGB de cada PNG com a prévia aprovada, inclusive nas telas fora de foco. Uma perda confirmada de alarme, unidade, contorno ou área protegida impede a publicação do pacote.
- **Retomada e rastreabilidade** — o aplicativo confere a integridade do cache de OCR. A retomada de testes verifica a origem, os recursos, o executável e os resultados gravados. O inventário detecta alterações concorrentes.

## Ao atualizar

Esta versão usa o pipeline 41 e a revisão 40 do OCR. Reabra as sessões antigas, confira as prévias e valide o lote novamente antes de exportar. Se transferir uma sessão com a demonstração, mantenha o arquivo `.demo.jpg` junto ao projeto.

## Windows 10 e 11 x64

Escolha apenas um dos formatos. Compare o SHA-256 do arquivo baixado com o valor em `SHA256SUMS.txt`.

- **ZIP portátil** — extraia a pasta completa e abra `HMI_Migration_Tool.exe`. Mantenha as DLLs e os modelos junto ao executável.
- **MSI** — use o Windows Installer para instalar para o usuário atual.
- **Setup EXE** — execute o assistente de instalação para o usuário atual.

Consulte o [guia de uso](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.13/docs/GUIA_DE_USO.md) e os [critérios de verificação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.13/docs/QA_4.1.13.md).

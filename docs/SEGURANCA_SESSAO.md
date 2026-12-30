# Abertura de sessões no Windows

Ao abrir um projeto `.pivision`, o aplicativo verifica os caminhos de todas as origens antes de consultar qualquer uma delas. A regra vale para imagens, PDF e DOCX, inclusive nas páginas desmarcadas.

O aplicativo recusa projetos que apontam para compartilhamentos UNC, caminhos UNC estendidos, volumes ou dispositivos do Windows, como portas e canais nomeados. Para continuar, copie os documentos para uma pasta local e use as cópias locais como origens do projeto.

Caminhos relativos locais, letras de unidade e caminhos longos com o prefixo de unidade estendido continuam aceitos. A verificação examina a sintaxe do caminho. Ela não identifica redirecionamentos por links simbólicos ou unidades de rede mapeadas.

O projeto guarda os caminhos dos documentos para poder reabri-los. A identificação da configuração de OCR usa um resumo SHA-256. Ao salvar novamente uma sessão antiga, o aplicativo descarta identificações antigas com outro tamanho e solicita nova análise quando necessário.

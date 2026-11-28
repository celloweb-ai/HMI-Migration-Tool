# Alterações

## 2.1.1

- PDFium carregado uma vez por processo e reutilização de até dois documentos abertos.
- Cache persistente de miniaturas, limitado a 256 MiB e invalidado quando a origem muda.
- Pedidos da área visível substituem trabalhos antigos de rolagem; pré-carregamento de linhas adjacentes.
- Proteção das texturas visíveis e reutilização da imagem original nas alterações da prévia.
- Remoção da geração de prévias de alta resolução na grade de seleção.
- Correção do agendamento que podia repintar continuamente enquanto uma prévia estava pendente.
- Aviso específico para arquivo PDFium em uso (erro Windows 32), agrupamento de avisos e nova tentativa de miniaturas.
- Empacotamento por versão, preservando os binários de aplicativos abertos e evitando cópia de DLL idêntica.
- Testes de cache, invalidação, corrupção, limite em disco, fila de navegação e reutilização após mais de 40 páginas.
- Comando de benchmark PDF com verificação de zero renderizações adicionais no retorno.

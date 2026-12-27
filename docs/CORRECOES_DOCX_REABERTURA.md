# Figuras de DOCX após alteração da origem

Uma figura salva na sessão não deve ser interpretada com o recorte, espelhamento ou rotação antigos quando o Word foi alterado. A importação registra a mídia, a posição da ocorrência e sua transformação DrawingML. O carregamento confere esses três elementos no XML atual antes de decodificar a mídia.

Se a posição, a mídia ou a transformação divergir, o aplicativo pede a reimportação do DOCX e nova confirmação do recorte. Nenhuma transformação é atualizada silenciosamente. A sessão salva permanece disponível; o resultado antigo não recebe uma aprovação nova sobre a geometria incorreta.

Mudanças apenas nos pixels de uma mídia com a mesma colocação continuam carregando a imagem atual. A identidade de conteúdo existente invalida o OCR e a confirmação do recorte, exigindo a revisão da nova origem. A importação e o carregamento também recusam resultados se o arquivo mudar durante a leitura.

Sessões antigas sem posição de ocorrência são aceitas quando o membro e a transformação salvos identificam uma única figura no documento atual. Se o vínculo estiver ausente ou ambíguo, a mensagem solicita reimportação. Não se escolhe uma ocorrência arbitrária nem se altera a geometria para adaptar a sessão.

A estrutura DrawingML é lida sob os limites de ZIP/XML existentes e os metadados de figuras têm limite de 8 MiB. O cache global somente em RAM guarda até oito estruturas compartilhadas entre as threads, com orçamento total de 16 MiB de vetores/strings, vinculado à revisão de conteúdo do arquivo. Não guarda XML ou imagens. O mutex protege apenas consultas e alterações dos metadados; hash, ZIP/XML e decodificação ficam fora dele. Uma revisão nova invalida a anterior e os erros de vínculo também reutilizam a estrutura já verificada. A liberação dos documentos limpa as entradas globais e invalida sua geração, impedindo que leituras já em curso repovoem esse cache ao terminar. Dados temporários ainda usados por uma tarefa em curso são liberados ao concluir a tarefa.

As regressões em `src/ingest/docx_source_tests.rs` cobrem alteração de `srcRect`, espelhamento, rotação, troca de mídia, remoção e reordenação de ocorrências, fontes legadas únicas/ambíguas, atualização de pixels, reutilização e limite do cache e mudança do arquivo durante a leitura. O teste em `src/ingest/docx.rs` impede multiplicar referências grandes antes de aplicar o limite de metadados.

Essa correção não amplia o suporte a objetos Word vetoriais, grupos ou VML e não declara todos os DOCX equivalentes à renderização do Word. O cancelamento de chamadas de decodificação e a busca extensa continuam com os limites registrados em AUD/IE-09 até a conclusão da remediação específica.

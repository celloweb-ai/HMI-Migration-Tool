# Integração do modelo v12 — HMI Migration Tool 4.1.5

## Contrato de execução

O executável incorpora `assets/models/neutral_fill_v12.onnx`, com integridade
fixada pelo SHA-256 do manifesto adjacente. Não há modelo a instalar ou
preferência de segmentação. O pipeline de reconhecimento permanece em sua
versão atual; incorporar o modelo não invalida OCR compatível. A identidade dos
pesos e da política participa da aprovação da revisão e da exportação.

SHA-256 do asset incorporado:
`b55f5c408c16b1906ad6ba5b20bbcb1080ba80ed461961829efabcda685dab64`.

A entrada vem de `prepare_canvas`, com recorte real, título e tratamento de
barras da estação. A fonte preparada é conservada antes da limpeza. O modelo
recebe patches RGB de 192 × 192, NCHW float32, divididos por 255, com padding
cinza 192. A saída `fill_probs` deve ser finita, no intervalo [0,1], com forma
1 × 1 × 192 × 192. A média do núcleo erodido em 5 × 5 deve atingir 0,95.

O controlador usa componentes neutros da fonte, conectividade de oito vizinhos,
limites de geometria e densidade e preservação da borda de um pixel, inclusive
nos vazios internos. Qualquer interseção com texto reconhecido ou máscara
protegida veta o componente inteiro. O título centralizado conserva proteção
nas posições de origem e destino, inclusive sem texto OCR correspondente.
Somente pixels ainda neutros no resultado
podem mudar. A cor clara vem da mediana da superfície clara local. A aplicação
ocorre depois da limpeza heurística e antes da adaptação de fundo, rotação e
enquadramento. O QA de limpeza inclui o resultado do modelo antes das mudanças
intencionais de paleta; o QA final também verifica a imagem enquadrada.

Um plano completo é validado antes de alterar pixels. Saída inválida, falha do
runtime ou excesso de candidatos conservam a imagem heurística e registram um
erro bloqueante para revisão e exportação. Tentar novamente recupera a
preparação; falhas não autorizam remoções mais amplas.

## Reaproveitamento e recursos

Há uma sessão persistente ONNX Runtime CPU, quatro threads intra-operação e uma
inter-operação. Uma trava serializa inferências entre workers. Até 1.024 escores
escalares ficam em cache LRU, identificados pela fonte preparada, geometria do
componente, modelo e política. Não são armazenadas imagens nem decisões de
remoção nesse cache. A geração de privacidade invalida os escores; as máscaras
e decisões são reconstruídas em cada render. A política v3 examina até 1.024
propostas por imagem, uma por vez, e conserva até 256 regiões aprovadas no plano.
Somente os índices editáveis ficam retidos, com orçamento de 4.096.000 índices
de dois bytes (8.192.000 bytes). O núcleo de inferência é transitório. O limite
de propostas aumenta o trabalho possível em até quatro vezes; os limites de
memória retida e de concorrência não aumentam. Excesso de propostas, regiões
aprovadas ou memória invalida todo o plano antes de qualquer pintura. O
orçamento da exportação inclui as cópias e máscaras adicionais.

Prévia, QA e PNG do ZIP usam `render_final`. O JPG é codificado da mesma imagem
RGB com qualidade 100. `Tags.xlsx` continua contendo o texto original do OCR,
unidades e coordenadas finais, independentemente do clareamento de pixels.

## Validação

As regressões públicas cobrem integridade do asset, paridade com ONNX Runtime
independente, cache, proteções, geometria de recorte, bordas, vazios internos,
saídas inválidas, falhas transacionais e identidade da revisão sem novo OCR.
Os testes locais opt-in em `src/processing/v12_acceptance.rs` comparam as 40
telas congeladas com a candidata validada, exercitam ZIP com PNG/JPG/Excel e
importação direta de PDFs com OCR real. Seus resultados são registrados na
entrega; exigem os documentos privados e não são executados no CI público.

O [estudo comparativo](AVALIACAO_SEGMENTACAO_RESIDUAL.md) registra redução de
47,33% dos pixels residuais anotados no teste de 16 telas, com zero dano adicional
nas proteções avaliadas. Essa métrica pertence à amostra anotada; não certifica
todas as telas ou resolve pendências preexistentes de OCR. As 40 telas já
avaliadas deixam de ser testes inéditos para rodadas futuras. O modelo não
substitui o reconhecimento de texto.

## Resultados iniciais da integração

- Formatação e Clippy com `-D warnings` aprovados; 422 testes unitários e um
  teste CLI aprovados. Os 19 testes opt-in são separados da suíte normal.
- 17 testes Python de ferramentas e 25 de treinamento/promoção aprovados.
  Verificação offline de assets, neutralidade, audit e deny aprovados, mantendo
  os avisos existentes das dependências.
- 40 telas congeladas: zero diferenças nas imagens nativas e finais em relação
  à candidata v12 validada. Uma conferência independente com Pillow/NumPy
  verificou dimensões e todos os canais RGB das 80 imagens.
- Sete telas conservaram o ganho adicional do modelo, somando 1.185 pixels
  nativos clareados. Renderizar novamente não repetiu inferências. As 21 telas
  antes prontas continuaram prontas; as outras 19 telas conservaram suas
  pendências anteriores de OCR/QA, sem regressões de aprovação.
- As duas referências com ganho do modelo e QA aprovado geraram ZIPs válidos:
  PNG idêntico à prévia, JPG 3072 × 1806 e Excel com 44 e 22 tags. Texto original,
  unidades, coordenadas e referências às imagens conferiram.
- A regressão sintética pública exige edições adicionais do modelo, confere
  três fundos personalizados, preserva o OCR e verifica PNG/JPG/Tags.xlsx.
  O contrato de preparação com OCR real confirmou uma chamada ao reconhecer,
  nenhuma chamada adicional ao exportar e nova análise somente após mudar o
  recorte.
- O autoteste do executável 4.1.5 passou com OCR de imagem/PDF, exportação de
  duas telas, sete tags, proteções, geometria, cancelamento e preservação de
  arquivos existentes. O asset incorporado foi confirmado nos bytes do EXE.
- Os três casos de importação direta dos PDFs fornecidos concluíram OCR e v12.
  Dois passaram no QA e exportaram PNG exato, JPG e Excel com 23 e 44 tags;
  nessas telas o modelo clareou mais 293 e 3.911 pixels nativos. O terceiro
  permaneceu bloqueado por uma leitura e um status com tinta residual. O v12
  não modificou pixels nesse terceiro caso e a exportação não foi liberada.
  Os três reutilizaram os escores sem repetir inferências no render seguinte.

Os casos adicionais de importação direta dos documentos privados registram
recorte, OCR, estágio v12, QA e exportação em `pdf-acceptance.json` na entrega
local. A [correção posterior de contornos](CORRECAO_CONTORNOS_E_NAVEGACAO_4.1.5.md)
identificou as duas pontas de sinais que causavam os bloqueios do terceiro caso,
protegeu os mesmos pixels no passe de conclusão de glifos e manteve os limiares
do QA. Os três casos passaram e exportaram PNG/JPG/Excel com 23, 44 e 14 linhas
de tags. O teste agora exige exportação efetiva de todos os casos, preservação
das arestas/proteções e reaproveitamento do OCR; não aceita uma tela bloqueada
como resultado aprovado. As evidências e imagens permanecem privadas. Não houve
alteração dos pesos nem novo treinamento por causa dessa correção.

Os checks usam Rust MSVC 1.99.1. Para a execução local dos ensaios de pixels foi
usado `cargo test --workspace --locked` com os ajustes
`--config 'profile.test.package.hmi-migration-tool.opt-level=2'` e
`--config 'profile.test.package.hmi-migration-tool.debug=0'`. Esses ajustes só
afetam a compilação local dos testes. O CI mantém seu comando padrão, actions
fixadas, permissões e toolchain anteriores.

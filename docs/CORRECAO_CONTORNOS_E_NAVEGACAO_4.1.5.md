# Contornos e navegação superior — 4.1.5

## Causa e correção

Na terceira referência de importação PDF, as caixas OCR de um alarme e de uma
leitura incluíam pontas de sinais tracejados. O QA contava essas pontas como tinta
residual. Além disso, a conclusão das bordas das letras do alarme apagava parte
de um dos sinais, mesmo quando a borracha principal preservava seu contorno.

O detector agora comprova tracejados horizontais e verticais pela cor neutra,
espessura, alinhamento, repetição, intervalos e continuação fora da caixa OCR.
Uma junção externa comprovada pode encerrar o trem de traços; uma haste isolada
ou uma letra cortada não constitui essa prova. A leitura dos dois eixos usa a
imagem original, sem copiar ou girar a página completa, e conserva os limites
de área e alcance da busca.

A borracha principal, a conclusão das bordas dos glifos e o QA compartilham os
mesmos pixels de contorno comprovados na origem. Unidades, escolhas Manter e
áreas Proteger continuam impedindo a remoção. Tinta numérica e de alarme que
realmente permanece na imagem continua bloqueando a exportação; os limiares
do QA não foram relaxados.

## Indicação da estação

Os seletores superiores também são reconhecidos quando há uma legenda `CTRL:`
na mesma linha, mesmo sem uma legenda `MODULE`. A remoção exige dois rótulos
curtos reconhecidos com confiança suficiente, molduras fechadas distintas,
alinhamento e contexto da estação no canto superior direito. A regra não usa
nomes de instalações. Rótulos isolados, pares sem contexto e regiões protegidas
são conservados. O título e os contornos do processo permanecem fora da limpeza.
A superfície e a franja de um pixel das molduras comprovadas são preenchidas
com o fundo local, respeitando as regiões protegidas. Isso retira também os
pixels fracos das letras que não participavam da inundação por contraste.

## Regressões

- Um fixture neutro reproduz uma ponta horizontal dentro de `LL` e a retomada
  de um sinal vertical abaixo de um campo numérico. O teste exige remoção do
  texto, igualdade exata das unidades e dos contornos e zero bloqueios indevidos.
  O controle negativo exige que o texto ainda presente seja rejeitado pelo QA.
- Outro fixture cobre seletores sem legenda de módulo, a preservação de título
  e contorno, letras com diferença de apenas cinco níveis de cinza, a ausência
  de contexto e a escolha explícita Manter.
- O teste local `v12_real_pdf_crop_ocr_conversion_and_export` agora exige que
  todos os casos fornecidos passem no QA e exportem. Não considera uma tela
  bloqueada uma aceitação concluída. Confere PNG idêntico à prévia, dimensões
  do JPG, texto/unidades/coordenadas do Excel e reaproveitamento do OCR.

Os documentos e imagens de referência permanecem em `.dev/`, fora do Git.
Os testes públicos usam apenas desenhos sintéticos e os assets já distribuídos.
Os pesos do modelo v12, o reconhecimento v10 e o pipeline de sessões 18 não foram
alterados por esta correção.

## Checks executados

- Rust MSVC 1.99.1: `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets --locked -- -D warnings` e
  `cargo test --workspace --locked`: 424 testes unitários e um CLI aprovados;
  19 testes locais opt-in ficam fora da execução normal.
- Os testes locais de pixels usam adicionalmente
  `--config 'profile.test.package.hmi-migration-tool.opt-level=2'` e
  `--config 'profile.test.package.hmi-migration-tool.debug=0'`.
  O CI conserva seu comando e suas configurações anteriores.
- `python -m unittest discover -s tools -p 'test_*.py'`: 17 testes aprovados.
  A suíte opcional em `tools/model_training/tests`, executada no ambiente local
  com ONNX/PyTorch já instalado, aprovou outros 25 testes.
- Assets offline, neutralidade, audit e deny aprovados. As dependências não
  foram alteradas; os avisos já existentes continuam registrados nos logs.

A aceitação local com os documentos reais confere o ZIP de cada caso. Os três
casos de referência exportaram planilhas com 23, 44 e 14 linhas de tags,
respectivamente. O terceiro reutiliza o modelo sem modificar pixels; o bloqueio
era da interpretação dos contornos pelo QA, não da inferência.

Uma conferência independente da imagem final do terceiro caso verificou as sete
unidades reconhecidas: 7.642 pixels comparados, sem nenhuma alteração. Os dois
rótulos superiores ficaram integralmente na cor do fundo. O centro do sinal
antes apagado voltou a aparecer, e o PNG do ZIP continuou idêntico à prévia.

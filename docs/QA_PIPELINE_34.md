# Validação do pipeline 34

Esta geração reúne correções de OCR, remoção de indicadores, proteção de ilustrações, reabertura de documentos e fluxo de revisão. Os pesos ONNX não foram alterados nesta rodada.

O cache bruto de reconhecimento passa para a geração 32 e a identidade da análise para `recognition-4`. A nova geração evita reutilizar classificações anteriores de letras junto a linhas pontilhadas. Sessões e aprovações anteriores precisam de nova análise. Os originais e as decisões explícitas são preservados conforme o vínculo à origem. A política do controlador de preenchimento passa para `v8`, incluindo a prova de ilustrações emolduradas.

As ferramentas de QA usam a geração 34 e rejeitam resultados de gerações anteriores como evidência atual. A base 33 e seus relatórios continuam preservados para comparação. Referências de QA não autorizam remoções no aplicativo.

## Regressão anterior ao empacotamento da 4.1.8

As 45 telas foram processadas pelo mesmo executável de validação com o OCR recalculado. O QA de imagem aprovou as 45, sem regiões pendentes. A conferência de texto, tipo e ação encontrou 237 de 240 correspondências na base original e 240 na revisão R1. Três anotações foram corrigidas após inspeção de BAD, LL e AUTO. As três imagens foram idênticas com as duas bases.

A leitura de scfh foi conferida em sete ocorrências. Cinco telas passaram pela exportação com planilha. A comparação com a rodada anterior manteve os 4.778.874 pixels de contornos monitorados e a tinta das unidades comparáveis. O controle de contraste repetiu 35 áreas já examinadas em 18 telas, incluindo três visores de fundo escuro.

Duas telas tinham referência integral, 39 tinham amostras e quatro passaram apenas pelos controles gerais. O lote também serviu à calibração. O resultado mede as ocorrências conferidas e não garante todos os símbolos ou traços curtos de um novo projeto. A verificação dos pacotes Windows é registrada separadamente nos arquivos da versão.

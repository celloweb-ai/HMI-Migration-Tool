# HMI Migration Tool 4.1.14

## O que mudou

Esta revisão parte da 4.1.13 e integra seletivamente as correções da auditoria. Mantém os recursos de revisão, salvamento concorrente, processamento de campos e captura nativa do Windows. O modelo v12 permanece com os mesmos pesos.

- A limpeza cromática valida o lote inteiro antes de alterar a imagem. Um limite encontrado depois da primeira ocorrência não deixa uma remoção parcial.
- A limpeza de ícones de alarme preserva uma tubulação que atravessa o ícone quando a continuidade e as laterais da linha são comprovadas na origem. O alcance da remoção do ícone e das bordas suavizadas permanece controlado.
- A revisão trata componentes compactos verdes e azuis ainda sem papel estático comprovado, conservando as proteções e a decisão por ocorrência. A conversão em cinza não comprova a retirada de um estado.
- Importação, inventário e exportação conferem capacidade, identidade da origem e avisos antes de promover o resultado. Identificadores de tela não representam a quantidade de páginas do projeto.
- A evidência da interface vincula os 23 cenários ao executável, aos estados observados e às imagens completas, preservando a captura nativa do Windows.
- O guia de uso mantém a ação Fechar dentro da janela após vários quadros e redimensionamentos. O aceite da ajuda exige a geometria visível do controle, além do estado de abertura.
- O empacotamento localiza o conjunto x64 redistribuível nas instalações compatíveis do Visual Studio e conserva a verificação de origem, assinatura do fornecedor e hashes.
- A promoção de modelos exige identificação da fonte compilada e revisão visual vinculada à candidata; esta revisão não treina nem promove novos pesos.

## Ao atualizar

O pipeline de renderização é 42, o reconhecimento passa à revisão 41 e o formato de sessão passa à revisão 37. Preserve uma cópia da sessão anterior antes de salvar na nova versão. Reabra as origens, confira as decisões e valide as prévias antes de exportar. As versões anteriores não devem ser usadas para sobrescrever uma sessão gravada pela 4.1.14.

Escolha um formato Windows x64: ZIP portátil, MSI ou Setup EXE. Preserve modelos e DLLs junto ao executável. Os hashes e os relatórios que acompanham a distribuição identificam os ensaios efetivamente concluídos. A 4.1.13 permanece disponível no histórico.

Consulte o [guia de uso](GUIA_DE_USO.md), os [critérios desta revisão](QA_4.1.14.md) e o [guia de instalação](INSTALADORES_WINDOWS.md). O aceite técnico da distribuição não constitui certificação Honeywell ou homologação de toda sinótica no PI Vision.

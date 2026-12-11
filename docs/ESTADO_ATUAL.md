# Estado atual — Migração HMI Migration Tool 4.0

Versão em desenvolvimento: **4.0.0**, baseada na 3.1.1. Esta página não declara a refatoração inteira concluída nem um novo CI aprovado.

## Frentes

| Frente | Estado |
|---|---|
| Neutralidade e contrato opcional | Implementação e validação iniciais em andamento. |
| Política de segurança e tipos semânticos | Pendente. |
| Imagens, resoluções e inventários | Pendente. |
| Fidelidade e geometria compartilhada | Pendente. |
| OCR, deskew, privacidade e performance | Pendente. |
| UI, arquitetura, testes e empacotamento | Pendente. |

O fixture de segmentação é sintético e não treinado. Não há pesos de cliente na distribuição nova. O gate inspeciona arquivos atuais versionados e o pacote; histórico Git e artefatos anteriores exigem tratamento separado.

O achado N16 mantém o escopo existente de importação. Leia [Refatoração 4.0](REFATORACAO_4.0.md) para a cobertura dos demais achados e das verificações.

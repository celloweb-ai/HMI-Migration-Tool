# Organização interna do HMI Migration Tool

O executável Windows em `src/main.rs` cuida do subsistema e do console. A entrada `run` de `src/lib.rs` restringe a busca de DLLs antes de iniciar a interface ou a linha de comando. Os testes de unidade do aplicativo usam essa mesma biblioteca. O teste de integração da CLI continua iniciando o executável.

## Onde alterar cada regra

| Responsabilidade | Implementação | Limite |
| --- | --- | --- |
| Medições e transformações de pixels | `pixel_ops.rs`, `image_geometry.rs` | Aritmética, arredondamento e interpolação ficam separados das decisões de remoção. |
| Geometria de tinta e leitura de comandos | `cv/ink.rs`, `cv/nan_geometry.rs`, `pump_modes.rs` | OCR, proteção e desenho compartilham as evidências de origem. Só o renderizador altera a saída. |
| Vocabulário | `domain_profile.rs` | Cada detector tem um contexto. Admitir um prefixo em uma grade de comandos não o habilita automaticamente na identificação de bombas. |
| Página e vínculos | `model.rs`, `model/readouts.rs`, `model/seals.rs`, `model/spatial.rs` | A representação serializada e a política das regiões independem do motor de OCR. |
| Reconhecimento | `ocr/page.rs`, `ocr/valve_alarms.rs`, `ocr/last_good.rs` | A identidade do motor, o recorte e a revisão da origem controlam o reaproveitamento. |
| Interface | `app.rs`, `app_session.rs` | Os grupos de estado têm ciclos de vida distintos. Ao desfazer, a geração anterior perde validade. Respostas atrasadas não podem concluir uma busca nova. |

`Page::from_source` cria o modelo sem consultar o ambiente de OCR. `Page::new` associa a identidade do motor. Ao retomar uma sessão, `needs_ocr` confere a validade do resultado antes de reutilizá-lo.

## Compatibilidade

As quatro constantes de `src/versions.rs` começam em 36 para conservar os identificadores existentes. Cada uma pode evoluir separadamente. Uma mudança que afete vários contratos exige avaliar cada um deles.

| Constante | Quando revisar | Uso persistido |
| --- | --- | --- |
| `SESSION_SCHEMA` | Estrutura e migração da sessão | `version` na raiz da sessão |
| `PAGE_ANALYSIS` | Interpretação de uma página analisada, incluindo refinamentos | `pages[].pipeline_version` e chave de análise |
| `THUMBNAIL_CACHE` | Geração de miniaturas | Chave de miniatura |
| `RENDER_PIPELINE` | Normalização, máscaras ou validade da aprovação | `pipeline_version` em `quality.json`, identificação da revisão e evidências de renderização |

O cache do detector e da fusão conserva sua versão própria em `ocr/recognition_cache.rs`. A análise de página também inclui o refinamento executado após a leitura desse cache. As ferramentas Python consultam as três revisões aplicáveis à inspeção em `tools/qa_inventory.py`. O teste `test_inspection_and_rust_use_the_same_independent_revisions` verifica a correspondência com Rust.

## Verificação

Uma alteração puramente estrutural deve produzir as mesmas imagens intermediárias, o mesmo PNG final e as mesmas decisões de QA. Compare também o resultado de abrir uma sessão anterior. Os tempos do OCR podem variar. A igualdade com uma execução anterior mede regressão. Para medir cobertura, use as [referências independentes de OCR](COBERTURA_OCR.md).

O comando `python tools/accept_preparation.py` seleciona o executável de testes da biblioteca, executa o contrato com OCR real e exige o ZIP produzido. O contrato compara a prévia com o PNG exportado.

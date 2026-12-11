# Modelos locais — HMI Migration Tool 4.0

Os modelos OCR públicos são provisionados pelo manifesto com hashes. A segmentação é opcional e não possui pesos de cliente distribuídos nesta versão.

Para usar um modelo local autorizado, forneça `hmi_canvas_seg.onnx` e `hmi_canvas_seg.json`. Classes e ações são declaradas no JSON, incluindo `preserve_static`. A redistribuição não é autorizada automaticamente pelo uso local.

Veja o [contrato canônico](../../docs/SEGMENTACAO_ONNX_V10.md) e o [estado da refatoração](../../docs/REFATORACAO_4.0.md). O fixture de testes é sintético, não treinado e não serve para segmentação de produção.

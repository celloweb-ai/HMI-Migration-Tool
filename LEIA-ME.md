# HMI Migration Tool 4.1 — Manual rápido

Versão 4.1.2. O aplicativo prepara imagens de fundo para Experion PKS e PI Vision. No Windows 10/11 x64, siga o desbloqueio abaixo, extraia o pacote completo e mantenha as pastas de modelos e as DLLs junto ao executável.

## Desbloqueio do pacote no Windows

O pacote é destinado ao uso interno. Use a origem autorizada pela organização e confira a versão antes de executá-lo.

1. Depois de baixar o ZIP pelo navegador e **antes de extrair**, abra suas Propriedades, marque **Desbloquear** e clique em Aplicar. A opção aparece quando o arquivo possui a marca de download. Em PowerShell, a alternativa é:

   ```powershell
   Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.2_Windows_x64_Portatil.zip'
   ```

2. Extraia todo o ZIP. Se o download do Actions vier em um ZIP externo contendo o `Portatil.zip`, desbloqueie também o ZIP interno antes de extraí-lo.
3. Dentro da pasta extraída, dê duplo clique em **`Desbloquear.cmd`**. Leia o resultado e pressione uma tecla para fechar. O wrapper chama o Windows PowerShell com `-NoProfile -ExecutionPolicy Bypass -File`, com Bypass restrito àquele processo.
4. Abra **`HMI_Migration_Tool.exe`** ou `Abrir_HMI_Migration_Tool.cmd`.

`Desbloquear.ps1` localiza a pasta em que está instalado e percorre seus arquivos e subpastas com `Unblock-File`. Arquivos já desbloqueados podem ser processados novamente. Falhas são listadas individualmente, os demais arquivos continuam sendo processados e qualquer falha gera código de saída diferente de zero. Os dois scripts também constam em `SHA256SUMS.txt`.

A marca da Web (MOTW) é o fluxo NTFS `Zone.Identifier`, aplicado ao arquivo no computador que o baixa. Remover essa marca durante o CI não impede que o navegador a aplique novamente. A [documentação de Unblock-File](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/unblock-file?view=powershell-5.1) explica sua remoção. Os scripts não alteram registro, GPO nem ExecutionPolicy global e não concedem permissões administrativas. Eles não assinam o executável nem garantem liberação diante de regras corporativas de SmartScreen ou controle de aplicações; nesses casos, use o canal de TI da organização.

### Outros canais internos

Com GitHub CLI instalado e acesso ao repositório, obtenha o artefato pelo terminal:

```powershell
gh run download --repo celloweb-ai/HMI-Migration-Tool --name HMI-Migration-Tool-Windows-x64 --dir '.\downloads'
```

Para selecionar uma execução específica, informe seu ID logo após `download`. O artefato contém o `Portatil.zip`; extraia o pacote e execute `Desbloquear.cmd`. O comando é uma alternativa ao download pelo navegador, não uma promessa de dispensa das políticas do Windows. Veja o [manual do GitHub CLI](https://cli.github.com/manual/gh_run_download).

Para distribuição gerenciada, a equipe de TI pode disponibilizar o pacote em um compartilhamento interno ou via Intune, validando integridade, permissões e regras de confiança da organização. O aplicativo não precisa baixar componentes durante o uso.

## Uso do aplicativo

1. Em **Selecionar telas**, use Adicionar arquivos e marque as telas do lote.
2. Em **Delimitar**, confira o recorte e o título. Use Confirmar recortes para aceitar o lote.
3. **Confirmar recortes** abre **Revisar** e inicia automaticamente a preparação do lote, priorizando a tela em foco. Confira as comparações já prontas enquanto as demais são processadas. O progresso indica telas prontas e o uso de ONNX ou heurísticas. Validar e continuar acompanha essa fila e direciona aos bloqueios. A aparência original e as cores de PSD/HIPPS/ESD são preservadas por padrão.
4. Em **Exportar**, escolha PNG sem perdas (padrão) ou JPG com qualidade fixa de 95. O ZIP contém somente imagens em **3072 × 1806 px**, com proporções preservadas. Use Exportar ZIP e escolha o destino.

Inventários CSV/XLSX/JSON são operações separadas no menu Inventário da revisão. Preserve os campos de identidade e geometria ao editar. Existem exemplos em `templates/` no repositório.

Arquivo reúne abrir/salvar sessão, desfazer e refazer. Ajuda reúne demonstração e informações; Preferências reúne idioma e tema. Zoom, arraste, divisória e ampliação ficam junto às imagens. Ctrl+Enter executa a ação principal da etapa.

Em Ajustes Avançados, Tratar imagem degradada aplica redução de ruído conservadora somente quando solicitado. Sessões antigas mantêm seus efeitos explícitos, identificados como legados; Restaurar ajustes os substitui de forma reversível. O modelo ONNX é opcional, com confiança fixa de 95% e fallback heurístico sem bloquear OCR.

Em Privacidade, use somente RAM ou limpe o cache OCR em disco. Isso não exclui sessões ou inventários salvos explicitamente. O OCR funciona localmente com modelos multilíngues incluídos.

Mantenha os documentos originais junto ao projeto de revisão: sessões referenciam as origens e não as incorporam. Consulte [Guia](docs/GUIA_DE_USO.md) e [Estado atual](docs/ESTADO_ATUAL.md).

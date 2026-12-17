# HMI Migration Tool 4.1 — Manual rápido

Versão 4.1.1. O aplicativo prepara imagens de fundo para Experion PKS e PI Vision. No Windows 10/11 x64, siga o desbloqueio abaixo, extraia o pacote completo e mantenha as pastas de modelos e as DLLs junto ao executável.

## Desbloqueio do pacote no Windows

O pacote é destinado ao uso interno. Use a origem autorizada pela organização e confira a versão antes de executá-lo.

1. Depois de baixar o ZIP pelo navegador e **antes de extrair**, abra suas Propriedades, marque **Desbloquear** e clique em Aplicar. A opção aparece quando o arquivo possui a marca de download. Em PowerShell, a alternativa é:

   ```powershell
   Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.1_Windows_x64_Portatil.zip'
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

1. Selecione as telas de PDFs, imagens raster compatíveis ou mídia raster de DOCX.
2. Revise o recorte, incluindo o título e os selos estáticos de segurança.
3. Configure o fundo, a limpeza e as regiões numéricas; compare com o original usando zoom, arraste e divisória. O padrão preserva selos PSD/HIPPS/ESD e limites L/LL/H/HH. Ajuste preservações manuais antes de exportar.
4. Exporte PNG sem perdas (padrão) ou JPG. O ZIP contém somente imagens. PI Vision 3072×1806 é a resolução padrão; Experion, Full HD, QHD e UHD também estão disponíveis.

Inventários CSV/XLSX/JSON são operações separadas na etapa 3, com coordenadas da imagem final. Para editar um inventário, exporte primeiro a revisão atual e preserve os campos de identidade e geometria. Existem exemplos em `templates/` no repositório.

Idioma, temas claro/escuro, ajuda e Privacidade ficam no cabeçalho. As etapas têm uma barra própria. Sliders aceitam arraste e teclado; o campo ao lado permite editar o valor diretamente.

Em Privacidade, use somente RAM ou limpe o cache OCR em disco. Isso não exclui sessões ou inventários salvos explicitamente. O OCR funciona localmente com modelos multilíngues incluídos. Nitidez fica desligada por padrão; experimente ajustes moderados somente quando a origem precisar.

Mantenha os documentos originais junto ao projeto de revisão: sessões referenciam as origens e não as incorporam. Consulte [Guia](docs/GUIA_DE_USO.md) e [Estado atual](docs/ESTADO_ATUAL.md).

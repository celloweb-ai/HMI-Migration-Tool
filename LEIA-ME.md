# HMI Migration Tool 4.1.4 — Manual rápido

O aplicativo prepara imagens de fundo de sinóticos industriais para PI Vision. No Windows 10/11 x64, siga o desbloqueio abaixo, extraia o pacote completo e mantenha as pastas de modelos e as DLLs junto ao executável. A distribuição 4.1.4 oferece ZIP portátil, MSI e Setup EXE; use uma das rotas de instalação. A ajuda completa abre por F1 ou Ajuda → Guia de uso, com índice e busca.

## Desbloqueio do pacote no Windows

O pacote é destinado ao uso interno. Use a origem autorizada pela organização e confira a versão antes de executá-lo.

1. Depois de baixar o ZIP pelo navegador e **antes de extrair**, abra suas Propriedades, marque **Desbloquear** e clique em Aplicar. A opção aparece quando o arquivo possui a marca de download. Em PowerShell, a alternativa é:

   ```powershell
   Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.4_Windows_x64_Portatil.zip'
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

1. Em **Selecionar telas**, use Adicionar arquivos e marque o lote. A abertura mostra todos os formatos aceitos. TIFF multipágina precisa ser separado em arquivos individuais.
2. Em **Delimitar**, confira o recorte, incluindo o título, e use Confirmar recortes. A preparação começa automaticamente, com a tela em foco primeiro.
3. Em **Revisar e exportar**, acompanhe OCR/reaproveitamento e telas prontas, confira a comparação e resolva as pendências. **Exportar ZIP** valida o lote e pede o destino na mesma etapa.

   Em **MOS e alarmes**, marque uma ocorrência para retirá-la ou desmarque para mantê-la no sinótico. **Ver na imagem** destaca a região. As decisões permitem desfazer/refazer e são salvas na sessão; as imagens exportadas respeitam a mesma seleção. As unidades L (litros) e h (horas) permanecem separadas dos alarmes L/LL/H/HH.

O ZIP contém um PNG sem perdas e um JPG de qualidade 100 por tela, além de Tags.xlsx consolidado. O perfil fixo é 3072 × 1806 px, com proporções preservadas. PNG é a referência de pixels; JPG ainda usa compressão com perdas.

O inventário de edição CSV/XLSX/JSON é secundário. A planilha de tags acompanha automaticamente o ZIP. Preserve identidades e geometria ao reimportar inventários; arquivos schema 1 precisam ser reexportados como schema 2 antes da edição.

Arquivo reúne sessões e desfazer/refazer. Ajuda reúne orientações; Preferências reúne idioma e tema. Ctrl+Enter executa a ação principal. Os controles de comparação, zoom e navegação ficam junto às imagens.

Cancelar preparação conserva resultados válidos. Tentar novamente recupera falhas. Uma revisão alterada ou reprovada não é publicada silenciosamente. Mantenha os documentos originais: a sessão os referencia, sem incorporá-los.

A integração de segmentação foi removida. Os modelos ONNX incluídos pertencem ao OCR e são necessários ao reconhecimento. Não apague a pasta models nem as DLLs do pacote.

Veja [Guia](docs/GUIA_DE_USO.md), [templates](templates/README.md) e [Estado atual](docs/ESTADO_ATUAL.md).

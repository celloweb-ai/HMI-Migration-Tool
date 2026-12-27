# HMI Migration Tool 4.1.8 — Manual rápido

Revise o fundo na escala de destino antes de inserir os dados dinâmicos no PI Vision. Confira os contornos e as unidades. Na aba Ocorrências, consulte a função PV ou SP e o identificador da unidade, quando disponíveis.

O aplicativo prepara imagens de fundo de sinóticos industriais para PI Vision. No Windows 10/11 x64, siga o desbloqueio abaixo, extraia o pacote completo e mantenha as pastas de modelos e as DLLs junto ao executável. A distribuição 4.1.8 oferece ZIP portátil, MSI e Setup EXE; use uma das rotas de instalação. A ajuda completa abre por F1 ou Ajuda → Guia de uso, com índice e busca.

## Desbloqueio do pacote no Windows

O pacote é destinado ao uso interno. Use a origem autorizada pela organização e confira a versão antes de executá-lo.

1. Depois de baixar o ZIP pelo navegador e **antes de extrair**, abra suas Propriedades, marque **Desbloquear** e clique em Aplicar. A opção aparece quando o arquivo possui a marca de download. Em PowerShell, a alternativa é:

   ```powershell
   Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.8_Windows_x64_Portatil.zip'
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

1. **Selecionar telas**: adicione as origens e marque o lote. TIFF multipágina deve ser separado em arquivos individuais.
2. **Delimitar**: confira o recorte e o título; Confirmar recortes inicia a preparação automática.
3. **Revisar**: compare origem e resultado. O OCR ativo tem indicador vermelho pulsante e barra de progresso do trabalho real. Pendências permite corrigir somente exceções de análise, regiões e associações.
4. **Exportar**: confira o lote e use Exportar ZIP. Origem, recortes, preparação e QA são revalidados antes da escolha do destino.

A limpeza retira leituras numéricas confirmadas e as indicações dinâmicas M, M*, SBY e DTY. As caixas **MOS, ASUO e MSUO** conservam a sigla e a moldura completa, inclusive a borda superior. A limpeza retira o realce de ativação e a contagem regressiva. As placas UCP e LCP também conservam a identificação.

O programa retira **L, LL, H e HH** quando a posição junto ao visor, a tag, a leitura, a moldura e o símbolo de prioridade confirmam uma indicação de alarme ativo. As mesmas letras permanecem em limites fixos, legendas e unidades. Em campos compostos, o número só sai quando o programa consegue separá-lo da unidade.

Nas tabelas de limites de nível reconhecidas, a limpeza retira os valores e conserva as siglas, unidades e linhas da grade. Nos seletores, esvazia os campos variáveis e mantém as referências de equipamento no inventário. A fila de pendências localiza as ocorrências da tela atual na imagem original. Ela permite corrigir a análise sem desenhar novas regiões.

A prévia e as imagens exportadas usam somente branco, preto e tons de cinza. A imagem original é preservada para comparação.

Preenchimentos escuros comprovados em níveis, válvulas, atuadores e campos circulares passam a claros, mantendo contornos, textos e unidades. A identificação de ESD/PSD/HIPPS é preservada; PSD com preenchimento comprovado usa letras pretas sobre cinza claro.

Passe o cursor sobre botões, ícones e campos para obter ajuda, inclusive quando desabilitados. F1 abre o guia completo.

O ZIP contém um PNG sem perdas por tela e Tags.xlsx consolidado. A cópia JPG de qualidade 100 é opcional e vem habilitada por padrão. A planilha conserva todas as ocorrências de tags OCR, leituras originais e unidades associadas, coordenadas normalizadas/em pixels e nomes das imagens. Associações ambíguas ficam vazias para correção. O perfil padrão é 3072 × 1806 px, com proporções preservadas. PNG é a referência de pixels; JPG usa compressão com perdas.

O inventário de edição CSV/XLSX/JSON é secundário. A planilha de tags acompanha automaticamente o ZIP. Preserve identidades e geometria ao reimportar inventários; arquivos schema 1 precisam ser reexportados como schema 2 antes da edição.

Arquivo reúne sessões e desfazer/refazer. Ajuda reúne orientações; Preferências reúne idioma e tema. Ctrl+Enter executa a ação principal. Os controles de comparação, zoom e navegação ficam junto às imagens.

Cancelar preparação conserva resultados válidos. Tentar novamente recupera falhas. Uma revisão alterada ou reprovada não é publicada silenciosamente. Mantenha os documentos originais: a sessão os referencia, sem incorporá-los.

O modelo v12 de preenchimentos neutros está incorporado ao executável e atua automaticamente, preservando textos e áreas protegidas. Não exige configuração nem instalação separada. Os modelos OCR e o ONNX Runtime continuam necessários: não apague a pasta models nem as DLLs do pacote. Em caso de falha na preparação, confira os arquivos do pacote e use Tentar novamente na tela afetada.

Veja [Guia](docs/GUIA_DE_USO.md), [templates](templates/README.md) e [Revisão e exportação](docs/REVISAO_E_EXPORTACAO.md).

# HMI Migration Tool 4.1.14 — Manual rápido

Revise o fundo na escala de destino antes de inserir os dados dinâmicos no PI Vision. Confira os contornos e as unidades. Na aba Ocorrências, consulte a função PV ou SP e o identificador da unidade, quando disponíveis.

O aplicativo prepara imagens de fundo de sinóticos industriais para o PI Vision. No Windows 10 ou 11 x64, escolha uma opção da versão 4.1.14. O MSI e o Setup EXE instalam o programa para o usuário atual. Para usar o ZIP portátil, siga as instruções abaixo e mantenha as pastas de modelos e as DLLs junto ao executável. A ajuda completa abre com F1 ou Ajuda → Guia de uso.

A interface precisa de um driver com **OpenGL 2.0 ou superior**. Usar OCR em CPU não elimina esse requisito gráfico; confira o driver também em máquinas virtuais e sessões remotas.

## Desbloqueio do pacote no Windows

O pacote é destinado ao uso interno. Use a origem autorizada pela organização e confira a versão antes de executá-lo.

1. Depois de baixar o ZIP pelo navegador e **antes de extrair**, abra suas Propriedades, marque **Desbloquear** e clique em Aplicar. A opção aparece quando o arquivo possui a marca de download. Em PowerShell, a alternativa é:

   ```powershell
   Unblock-File -LiteralPath '.\HMI_Migration_Tool_4.1.14_Windows_x64_Portatil.zip'
   ```

2. Extraia todo o ZIP. Se o download do Actions vier em um ZIP externo contendo o `Portatil.zip`, desbloqueie também o ZIP interno antes de extraí-lo.
3. Dentro da pasta extraída, dê duplo clique em **`Desbloquear.cmd`**. Leia o resultado e pressione uma tecla para fechar. O wrapper chama o Windows PowerShell com `-NoProfile -ExecutionPolicy Bypass -File`, com Bypass restrito àquele processo.
4. Abra **`HMI_Migration_Tool.exe`** ou `Abrir_HMI_Migration_Tool.cmd`.

`Desbloquear.ps1` localiza a pasta em que está instalado e percorre seus arquivos e subpastas com `Unblock-File`. Arquivos já desbloqueados podem ser processados novamente. Falhas são listadas individualmente, os demais arquivos continuam sendo processados e qualquer falha gera código de saída diferente de zero. Os dois scripts também constam em `SHA256SUMS.txt`.

A marca da Web (MOTW) é o fluxo NTFS `Zone.Identifier`, aplicado ao arquivo no computador que o baixa. Remover essa marca durante o CI não impede que o navegador a aplique novamente. A [documentação de Unblock-File](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/unblock-file?view=powershell-5.1) explica sua remoção. Os scripts não alteram registro, GPO nem ExecutionPolicy global e não concedem permissões administrativas. Eles não assinam o executável nem garantem liberação diante de regras corporativas de SmartScreen ou controle de aplicações; nesses casos, use o canal de TI da organização.

### Outros canais internos

Com a CLI do GitHub instalada e acesso ao repositório, obtenha o portátil e os arquivos de conferência da versão 4.1.14 pelo terminal.

```powershell
gh release download v4.1.14 --repo celloweb-ai/HMI-Migration-Tool --pattern '*_Portatil.zip' --pattern 'SHA256SUMS.txt' --dir '.\downloads'
```

Compare o SHA-256 do ZIP com a linha correspondente em `SHA256SUMS.txt`. Depois, extraia o pacote e execute `Desbloquear.cmd`. Consulte o [manual da CLI do GitHub](https://cli.github.com/manual/gh_release_download).

Para distribuição gerenciada, a equipe de TI pode disponibilizar o pacote em um compartilhamento interno ou via Intune, validando integridade, permissões e regras de confiança da organização. O aplicativo não precisa baixar componentes durante o uso.

## Uso do aplicativo

1. Em **Selecionar telas**, adicione as origens e marque as telas do lote. Separe as páginas de TIFF multipágina em arquivos individuais antes da importação.
2. Em **Delimitar**, confira o recorte e o título. Use **Confirmar recortes** para iniciar a preparação automática.
3. Em **Revisar**, compare os dois painéis. Abra **Mostrar revisão** para conferir a tela atual. Selecione uma pendência, confira o destaque na original e escolha **Manter na imagem** ou **Remover da imagem** quando disponível. Aguarde a nova prévia e valide o lote.
4. Em **Exportar**, confira o lote e use **Exportar ZIP**. O nome sugerido identifica a seleção e inclui a data e a hora. Ajuste o nome e o destino se necessário. O aplicativo verifica as imagens e a planilha antes de salvar o arquivo.

Se aparecer **Revisar bloqueio**, abra a ocorrência. Em uma leitura como `12,5 bar`, **Manter na imagem** conserva o campo inteiro. Para retirar apenas `12,5`, use **Separar valor e unidade** e confira se `bar` fica fora da área de remoção. Depois de remover, verifique a prévia. **Ctrl+Z** desfaz a última alteração. Se restarem apenas avisos, consulte **Revisar avisos** ou use **Continuar com avisos**.

A limpeza retira leituras numéricas confirmadas e as indicações dinâmicas M, M*, SBY e DTY. As caixas **MOS, ASUO e MSUO** conservam a sigla e a moldura completa, inclusive a borda superior. A limpeza retira o realce de ativação e a contagem regressiva. As placas UCP e LCP também conservam a identificação.

O programa retira **L, LL, H e HH** quando a posição junto ao visor, a tag, a leitura, a moldura e o símbolo de prioridade confirmam uma indicação de alarme ativo. As mesmas letras permanecem em limites fixos, legendas e unidades. Em campos compostos, o número só sai quando o programa consegue separá-lo da unidade.

Nas tabelas de limites de nível reconhecidas, a limpeza retira os valores e conserva as siglas, unidades e linhas da grade. Nos seletores, esvazia os campos variáveis e mantém as referências de equipamento no inventário. A fila de pendências localiza as ocorrências da tela atual na imagem original. Ela permite corrigir a análise sem desenhar novas regiões.

A prévia e as imagens exportadas usam somente branco, preto e tons de cinza. A imagem original é preservada para comparação.

Preenchimentos escuros comprovados em níveis, válvulas, atuadores e campos circulares passam a claros, mantendo contornos, textos e unidades. Confira as placas ESD, PSD e HIPPS. A placa PSD deve ter texto preto sobre cinza claro e moldura completa. Nas tríades reconhecidas junto às bombas, as letras ficam diretamente sobre o fundo e mantêm a posição original.

Passe o cursor sobre botões, ícones e campos para obter ajuda, inclusive quando desabilitados. F1 abre o guia completo.

O ZIP contém um PNG sem perdas por tela e Tags.xlsx consolidado. A cópia JPG de qualidade 100 é opcional e vem habilitada por padrão. A planilha conserva todas as ocorrências de tags OCR, leituras originais e unidades associadas, coordenadas normalizadas/em pixels e nomes das imagens. Associações ambíguas ficam vazias para correção. O perfil padrão é 3072 × 1806 px, com proporções preservadas. PNG é a referência de pixels; JPG usa compressão com perdas.

O inventário de edição CSV/XLSX/JSON é secundário. A planilha de tags acompanha automaticamente o ZIP. Preserve identidades e geometria ao reimportar inventários; arquivos schema 1 precisam ser reexportados como schema 2 antes da edição.

Em **Preferências → Idioma**, escolha **Português (Brasil)** ou **English (US)**. Os menus e a ajuda acompanham a escolha. Em **Preferências**, ajuste também o tema e o armazenamento local. Use **Arquivo** para salvar e reabrir sessões. Ctrl+Enter executa a ação principal da etapa.

Cancelar a preparação conserva os resultados válidos. Use **Tentar novamente** para recuperar falhas. Guarde os originais, pois a sessão referencia esses arquivos. Exportar com avisos mantém as pendências abertas para revisão.

O modelo v12 de preenchimentos neutros está incorporado ao executável e atua automaticamente, preservando textos e áreas protegidas. Não exige configuração nem instalação separada. Os modelos OCR e o ONNX Runtime continuam necessários: não apague a pasta models nem as DLLs do pacote. Em caso de falha na preparação, confira os arquivos do pacote e use Tentar novamente na tela afetada.

Veja [Guia](docs/GUIA_DE_USO.md), [templates](templates/README.md) e [Revisão e exportação](docs/REVISAO_E_EXPORTACAO.md).

<div align="center">

# Fluxit Copier

[English](../../README.md) · [Español](README.es.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · **Português (Brasil)** · [Polski](README.pl.md) · [日本語](README.ja.md) · [简体中文](README.zh-Hans.md)

</div>

**Copie arquivos com verificação. Proteja os originais.**

Fluxit Copier é um copiador gratuito e de código aberto para Windows 11 x64. Funciona offline e sem instalador, verifica cada cópia com BLAKE3 e não sobrescreve arquivos existentes por padrão.

> Guia rápido traduzido automaticamente, aguardando revisão. O manual detalhado continua em inglês. Não há afirmação de interface localizada.

## Baixar

A publicação mais recente é a prévia 0.1.0 Beta 3; ainda não há versão estável. Teste com arquivos que tenham backup. Usa Direct3D 12 e não é assinada.

[Notas Beta 3](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

- [ZIP portátil Windows](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip)
- [Hash SHA-256](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt)

Baixe da publicação oficial do GitHub e compare SHA-256 com o valor publicado. O hash correspondente verifica integridade, não autentica de forma independente o editor. Não ignore alertas Windows automaticamente; pare se não puder verificar a fonte ou o arquivo.

## Copiar com segurança

1. Extraia o ZIP para uma pasta local e mantenha `copycrate.exe` e `copycrate-desktop.exe` juntos. Abra o segundo, ainda com o nome antigo.
2. Adicione arquivos/pastas, escolha um destino existente e **Preview transfer** para revisar sem gravar.
3. **Copy and verify** verifica o arquivo temporário antes de confirmar. Um nome ocupado é relatado como conflito, não sobrescrito.
4. **Skip this file** pula o arquivo ativo e continua os demais. Pause e Stop são cooperativos; aguarde o resultado antes de fechar.
5. Corrija falhas e **Retry unresolved**; sucessos anteriores não são copiados ou verificados novamente. Em Advanced > Recovery files, salve fila e relatório juntos para reabrir e revisar depois, sem início automático.

O atalho opcional Send To do Explorador abre apenas os caminhos para revisão. Não inicia cópia, não escolhe destino nem substitui Copy/Move do Windows. Remova o atalho antes de mover o aplicativo portátil.

## Linha de comando

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

Remova `--preview` para copiar. Repita `--source` ou `--destination` se necessário. A CLI aceita filas JSON, relatórios e nova tentativa das linhas com falha usando relatório correspondente.

## Limites

Somente cópia: não move, substitui arquivos existentes ou retoma dentro de arquivo interrompido após fechar. Mantenha caminhos locais em filas/relatórios privados. Links, junctions, reparse points, fluxos NTFS nomeados e atributos de armazenamento não compatíveis são recusados; ACLs, proprietário e outros metadados não são certificados. Consulte a fidelidade NTFS; não é ferramenta certificada de backup ou sincronização.

Beta 3 passou em testes reais Explorer, cópia/conflito, recuperação somente de falhas e teclado a 100 %. Preview sem gravação/foco verificados a 125 %, 150 % e 175 %. A 200 %, controles principais cabiam no ambiente de teste; teclado completo e Narrator não foram qualificados.

[Guia desktop (inglês)](../DESKTOP.md) · [Fidelidade NTFS](../NTFS-FIDELITY.md) · [Manual completo](../../README.md) · [Roteiro](../../ROADMAP.md) · [MIT](../../LICENSE)

<!-- Source: Fluxit Copier main daad7b9d019f62711935861b230cf3fad463d6aa and README pilot; machine translated, review pending. -->

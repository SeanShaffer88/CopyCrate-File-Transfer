<div align="center">

# Fluxit Copier

[English](../../README.md) · [Español](README.es.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · **Italiano** · [Português (Brasil)](README.pt-BR.md) · [Polski](README.pl.md) · [日本語](README.ja.md) · [简体中文](README.zh-Hans.md)

</div>

**Copia i file con verifica. Proteggi gli originali.**

Fluxit Copier è un programma di copia gratuito e open source per Windows 11 x64. Funziona offline senza installazione, verifica le copie con BLAKE3 e per impostazione predefinita lascia intatti i file esistenti.

> Guida rapida tradotta automaticamente, in attesa di revisione. Il manuale dettagliato resta in inglese. Non si afferma che l'interfaccia sia localizzata.

## Scaricare

L'ultima versione pubblica è la prerelease 0.1.0 Beta 3; non esiste ancora una stabile. Testa con file di cui hai un backup. Usa Direct3D 12 e non è firmata.

[Note Beta 3](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

- [ZIP portatile Windows](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip)
- [Hash SHA-256](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt)

Scarica dalla pubblicazione ufficiale GitHub e confronta SHA-256 con la somma pubblicata. L'hash corrispondente verifica l'integrità, non il produttore in modo indipendente. Non ignorare automaticamente gli avvisi Windows; fermati se fonte o file non sono verificabili.

## Copiare in sicurezza

1. Estrai lo ZIP in una cartella locale e tieni insieme `copycrate.exe` e `copycrate-desktop.exe`. Avvia il secondo, che usa ancora il vecchio nome.
2. Aggiungi file o cartelle, scegli una destinazione esistente e **Preview transfer** per esaminare senza scrivere.
3. **Copy and verify** verifica il file temporaneo prima di confermare la copia. Un nome già occupato è segnalato come conflitto anziché sovrascritto.
4. **Skip this file** salta il file attivo e continua gli altri. Pause e Stop sono cooperativi; attendi il risultato prima di chiudere.
5. Risolvi gli errori e seleziona **Retry unresolved**; i file già completati non sono ricopiati né verificati di nuovo. In Advanced > Recovery files salva coda e rapporto insieme per riaprire e controllare il lavoro in seguito, senza avvio automatico.

Il collegamento opzionale Send To di Esplora file apre solo i percorsi da esaminare. Non avvia la copia, non sceglie una destinazione né sostituisce Copy/Move di Windows. Rimuovi il collegamento prima di spostare l'app portatile.

## Riga di comando

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

Rimuovi `--preview` per copiare. Ripeti `--source` o `--destination` se necessario. La CLI accetta code JSON, rapporti e ripetizione delle righe fallite con rapporto corrispondente.

## Limiti

Solo copia: nessuno spostamento, sostituzione di file esistenti o ripresa dentro un file interrotto dopo la chiusura. Mantieni privati i percorsi nelle code/rapporti. Link, junction, reparse point, flussi NTFS con nome e attributi di archiviazione non supportati vengono rifiutati; ACL, proprietario e altri metadati non sono certificati. Vedi la fedeltà NTFS; non è uno strumento certificato di backup o sincronizzazione.

Beta 3 ha superato test reali Explorer, copia/conflitto, recupero dei soli fallimenti e tastiera al 100 %. Anteprima senza scrittura e focus verificati al 125 %, 150 % e 175 %. Al 200 % i controlli principali rientravano nell'ambiente di prova; tastiera completa e Narrator non qualificati.

[Guida desktop (inglese)](../DESKTOP.md) · [Fedeltà NTFS](../NTFS-FIDELITY.md) · [Manuale completo](../../README.md) · [Roadmap](../../ROADMAP.md) · [MIT](../../LICENSE)

<!-- Source: Fluxit Copier main daad7b9d019f62711935861b230cf3fad463d6aa and README pilot; machine translated, review pending. -->

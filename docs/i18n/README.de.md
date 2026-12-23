<div align="center">

# Fluxit Copier

[English](../../README.md) · [Español](README.es.md) · [Français](README.fr.md) · **Deutsch** · [Italiano](README.it.md) · [Português (Brasil)](README.pt-BR.md) · [Polski](README.pl.md) · [日本語](README.ja.md) · [简体中文](README.zh-Hans.md)

</div>

**Dateien mit Verifikation kopieren. Originale schützen.**

Fluxit Copier ist ein kostenloser Open-Source-Dateikopierer für Windows 11 x64. Er arbeitet offline ohne Installer, prüft Kopien mit BLAKE3 und lässt vorhandene Dateien standardmäßig unverändert.

> Maschinell übersetzte Kurzanleitung, noch nicht geprüft. Das ausführliche Handbuch bleibt englisch. Eine lokalisierte Oberfläche wird nicht behauptet.

## Download

Neueste öffentliche Vorschau ist 0.1.0 Beta 3; es gibt noch keine stabile Veröffentlichung. Testen Sie mit gesicherten Dateien. Der Build nutzt Direct3D 12 und ist nicht signiert.

[Beta-3-Notizen](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

- [Portables Windows-ZIP](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip)
- [SHA-256-Prüfsumme](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt)

Laden Sie nur aus der offiziellen GitHub-Veröffentlichung und vergleichen Sie SHA-256 mit der veröffentlichten Prüfsumme. Eine Übereinstimmung bestätigt Integrität, nicht unabhängig den Herausgeber. Umgehen Sie Windows-Warnungen nicht automatisch; brechen Sie bei nicht überprüfbarer Quelle oder Datei ab.

## Sicher kopieren

1. ZIP in lokalen Ordner entpacken; `copycrate.exe` und `copycrate-desktop.exe` zusammen behalten. Zweite Datei starten; der alte Programmname wird noch verwendet.
2. Dateien/Ordner hinzufügen, vorhandenes Ziel wählen und **Preview transfer** zur schreibfreien Prüfung auswählen.
3. **Copy and verify** prüft die temporäre Datei vor dem Abschluss. Vorhandene Namen melden einen Konflikt statt Überschreiben.
4. **Skip this file** überspringt die aktive Datei und fährt fort. Pause und Stop arbeiten kooperativ; vor dem Schließen das Ergebnis abwarten.
5. Fehler beheben und **Retry unresolved** wählen; frühere Erfolge werden weder erneut kopiert noch geprüft. Unter Advanced > Recovery files Warteschlange und Bericht zusammen speichern, später öffnen und prüfen; kein automatischer Start.

Die optionale Explorer-Verknüpfung Send To öffnet nur die ausgewählten Pfade zur Prüfung. Sie startet keinen Kopiervorgang, wählt kein Ziel und ersetzt Windows Copy/Move nicht. Verknüpfung vor dem Verschieben der portablen App entfernen.

## Befehlszeile

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

`--preview` zum Kopieren entfernen. `--source` oder `--destination` bei Bedarf wiederholen. CLI unterstützt JSON-Warteschlangen, Berichte und Wiederholung fehlgeschlagener Zeilen mit passendem Bericht.

## Grenzen

Nur Kopieren: kein Verschieben, Ersetzen vorhandener Dateien oder Fortsetzen innerhalb einer unterbrochenen Datei nach dem Schließen. Lokale Pfade in Warteschlangen/Berichten privat halten. Links, Junctions, Reparse Points, benannte NTFS-Datenströme und nicht unterstützte Speicherattribute werden abgelehnt. ACLs, Eigentümer und andere Metadaten sind nicht zertifiziert. NTFS-Fidelität prüfen; keine zertifizierte Sicherungs- oder Synchronisierungslösung.

Beta 3 bestand reale Explorer-, Kopier-/Konflikt-, Nur-Fehler-Wiederholungs- und Tastaturtests bei 100 %. Schreibfreie Vorschau und Fokus bei 125 %, 150 %, 175 % geprüft. Bei 200 % passten Hauptkontrollen im Testsystem; vollständige Tastaturbedienung und Narrator nicht qualifiziert.

[Desktop-Anleitung (Englisch)](../DESKTOP.md) · [NTFS-Fidelität](../NTFS-FIDELITY.md) · [Vollständiges Handbuch](../../README.md) · [Roadmap](../../ROADMAP.md) · [MIT](../../LICENSE)

<!-- Source: Fluxit Copier main daad7b9d019f62711935861b230cf3fad463d6aa and README pilot; machine translated, review pending. -->

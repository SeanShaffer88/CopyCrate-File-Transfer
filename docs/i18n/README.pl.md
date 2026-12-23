<div align="center">

# Fluxit Copier

[English](../../README.md) · [Español](README.es.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português (Brasil)](README.pt-BR.md) · **Polski** · [日本語](README.ja.md) · [简体中文](README.zh-Hans.md)

</div>

**Kopiuj pliki z weryfikacją. Chroń oryginały.**

Fluxit Copier jest bezpłatnym kopierem open source dla Windows 11 x64. Działa offline bez instalatora, weryfikuje kopie za pomocą BLAKE3 i domyślnie nie nadpisuje istniejących plików.

> Skrócony przewodnik przetłumaczony maszynowo, oczekuje na weryfikację. Pełna instrukcja pozostaje po angielsku. Nie deklaruje się zlokalizowanego interfejsu.

## Pobieranie

Najnowsza publikacja to wersja przedpremierowa 0.1.0 Beta 3; brak wydania stabilnego. Testuj na plikach z kopią zapasową. Wersja korzysta z Direct3D 12 i nie jest podpisana.

[Informacje Beta 3](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

- [Windows ZIP portable](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip)
- [Suma SHA-256](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt)

Pobieraj z oficjalnego wydania GitHub i porównaj SHA-256 z opublikowaną sumą. Zgodność weryfikuje integralność, nie niezależnie wydawcę. Nie omijaj automatycznie ostrzeżeń Windows; przerwij, jeśli nie można zweryfikować źródła lub pliku.

## Bezpieczne kopiowanie

1. Rozpakuj ZIP do lokalnego folderu, zachowując razem `copycrate.exe` i `copycrate-desktop.exe`. Uruchom drugi, zachowujący dawną nazwę.
2. Dodaj pliki/foldery, wybierz istniejącą lokalizację docelową i **Preview transfer** do podglądu bez zapisu.
3. **Copy and verify** sprawdza plik tymczasowy przed zatwierdzeniem kopii. Zajęta nazwa jest zgłaszana jako konflikt, bez nadpisania.
4. **Skip this file** pomija aktywny plik i kontynuuje pozostałe. Pause i Stop działają kooperacyjnie; poczekaj na wynik przed zamknięciem.
5. Usuń przyczynę błędów i wybierz **Retry unresolved**; wcześniejsze sukcesy nie są ponownie kopiowane ani sprawdzane. W Advanced > Recovery files zapisz kolejkę i raport razem, aby potem otworzyć i przejrzeć bez automatycznego startu.

Opcjonalny skrót Send To w Eksploratorze tylko otwiera ścieżki do przejrzenia. Nie uruchamia kopiowania, nie wybiera celu i nie zastępuje Copy/Move Windows. Usuń skrót przed przeniesieniem programu portable.

## Wiersz poleceń

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

Usuń `--preview` aby kopiować. W razie potrzeby powtórz `--source` lub `--destination`. CLI obsługuje kolejki JSON, raporty i ponawianie błędnych wierszy z pasującym raportem.

## Ograniczenia

Tylko kopiowanie: bez przenoszenia, zastępowania istniejących plików ani wznawiania przerwanego pliku po zamknięciu. Zachowaj prywatność lokalnych ścieżek w kolejkach/raportach. Linki, junction, reparse points, nazwane strumienie NTFS i nieobsługiwane atrybuty pamięci są odrzucane; ACL, właściciel i inne metadane nie są certyfikowane. Zobacz zgodność NTFS; nie jest to certyfikowane narzędzie kopii zapasowej lub synchronizacji.

Beta 3 przeszła rzeczywiste testy Eksploratora, kopiowania/konfliktów, ponawiania samych błędów i klawiatury przy 100 %. Podgląd bez zapisu/fokus sprawdzono przy 125 %, 150 % i 175 %. Przy 200 % główne kontrolki mieściły się w środowisku testowym; pełna klawiatura i Narrator nie zostały zakwalifikowane.

[Przewodnik desktop (angielski)](../DESKTOP.md) · [Zgodność NTFS](../NTFS-FIDELITY.md) · [Pełna instrukcja](../../README.md) · [Plan rozwoju](../../ROADMAP.md) · [MIT](../../LICENSE)

<!-- Source: Fluxit Copier main daad7b9d019f62711935861b230cf3fad463d6aa and README pilot; machine translated, review pending. -->

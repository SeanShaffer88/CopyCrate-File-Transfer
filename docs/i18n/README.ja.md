<div align="center">

# Fluxit Copier

[English](../../README.md) · [Español](README.es.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português (Brasil)](README.pt-BR.md) · [Polski](README.pl.md) · **日本語** · [简体中文](README.zh-Hans.md)

</div>

**ファイルを検証してコピー。元のファイルを保護。**

Fluxit Copier は Windows 11 x64 向けの無料・オープンソースのファイルコピーソフトです。オフラインでインストール不要、BLAKE3 でコピーを検証し、既存ファイルは既定で上書きしません。

> 機械翻訳によるクイックガイドで、レビュー待ちです。詳細マニュアルは英語が正式版です。UI の翻訳対応を意味しません。

## ダウンロード

最新公開版はプレリリース 0.1.0 Beta 3 で、安定版はまだありません。バックアップ済みのファイルでテストしてください。Direct3D 12 を使用し、未署名です。

[Beta 3 リリースノート](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

- [Windows ポータブル ZIP](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip)
- [SHA-256 一覧](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt)

公式 GitHub リリースから入手し、公開チェックサムと SHA-256 を比較してください。ハッシュの一致は整合性を検証するもので、発行者を独立して認証するものではありません。Windows の警告を自動的に回避せず、配布元やファイルを確認できなければ中止してください。

## 安全にコピー

1. ZIP をローカルフォルダーに展開し、`copycrate.exe` と `copycrate-desktop.exe` を同じ場所に置きます。後者を開きます（旧実行ファイル名のままです）。
2. ファイル/フォルダーを追加し、既存の出力先を選択して **Preview transfer** で書き込みなしに確認します。
3. **Copy and verify** は一時ファイルを検証してから確定します。既存名は上書きせず競合として報告します。
4. **Skip this file** は現在のファイルをスキップして他を続行します。Pause と Stop は協調的に動作します。閉じる前に結果を待ってください。
5. エラーを修正して **Retry unresolved** を選ぶと、以前成功した項目は再コピーも再検証もしません。Advanced > Recovery files でキューとレポートをまとめて保存し、後で開いて確認できます。自動で開始しません。

任意のエクスプローラー Send To ショートカットは選択パスを確認用に開くだけです。コピー開始、出力先選択、Windows Copy/Move の置き換えは行いません。ポータブルアプリを移動する前にショートカットを削除してください。

## コマンドライン

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

コピーするには `--preview` を外します。必要に応じて `--source` や `--destination` を繰り返します。CLI は JSON キュー、レポート、一致するレポートでの失敗項目の再試行に対応します。

## 制限

コピーのみ：移動、既存ファイルの置換、終了後の中断ファイル内部からの再開はできません。キュー/レポートのローカルパスは非公開にしてください。リンク、ジャンクション、リパースポイント、NTFS 名前付きストリーム、非対応のストレージ属性は拒否されます。ACL、所有者、その他のメタデータは認証済みではありません。NTFS の詳細を参照してください。認証済みバックアップ・同期ツールではありません。

Beta 3 は実際の Explorer、コピー/競合、失敗のみの回復、100 % キーボード試験を通過しました。125 %、150 %、175 % の書き込みなしプレビューとフォーカスを確認済みです。200 % ではテスト環境で主要コントロールが収まりましたが、完全なキーボードと Narrator は未認定です。

[デスクトップガイド（英語）](../DESKTOP.md) · [NTFS の詳細](../NTFS-FIDELITY.md) · [完全マニュアル](../../README.md) · [ロードマップ](../../ROADMAP.md) · [MIT](../../LICENSE)

<!-- Source: Fluxit Copier main daad7b9d019f62711935861b230cf3fad463d6aa and README pilot; machine translated, review pending. -->

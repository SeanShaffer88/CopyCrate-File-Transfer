<div align="center">

# Fluxit Copier

[English](../../README.md) · [Español](README.es.md) · **Français** · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português (Brasil)](README.pt-BR.md) · [Polski](README.pl.md) · [日本語](README.ja.md) · [简体中文](README.zh-Hans.md)

</div>

**Copiez vos fichiers avec vérification. Protégez les originaux.**

Fluxit Copier est un copieur libre et gratuit pour Windows 11 x64. Hors connexion, sans installateur, il vérifie chaque copie avec BLAKE3 et ne remplace pas les fichiers par défaut.

> Guide rapide traduit automatiquement, en attente de révision. Le manuel détaillé reste en anglais. Aucune localisation de l'interface n'est affirmée.

## Télécharger

La dernière publication est la préversion 0.1.0 Beta 3 ; aucune version stable n'existe encore. Testez sur des fichiers sauvegardés. La version utilise Direct3D 12 et n'est pas signée.

[Notes Beta 3](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

- [ZIP portable Windows](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip)
- [Somme SHA-256](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt)

Téléchargez depuis la publication GitHub officielle et comparez SHA-256 à la somme publiée. Un hash identique vérifie l'intégrité, pas indépendamment l'éditeur. Ne contournez pas automatiquement les avertissements de Windows ; arrêtez-vous si la source ou le fichier ne peut être vérifié.

## Copier en sécurité

1. Extrayez le ZIP dans un dossier local et gardez ensemble `copycrate.exe` et `copycrate-desktop.exe`. Ouvrez le second, qui utilise encore l'ancien nom.
2. Ajoutez fichiers/dossiers, choisissez une destination existante, puis **Preview transfer** pour examiner sans écrire.
3. **Copy and verify** vérifie le fichier temporaire avant validation. Un nom déjà occupé est signalé en conflit au lieu d'être écrasé.
4. **Skip this file** saute le fichier actif et poursuit le reste. Pause et Stop sont coopératifs ; attendez le résultat avant fermeture.
5. Corrigez les erreurs puis **Retry unresolved** ; les réussites précédentes ne sont ni recopiées ni revérifiées. Advanced > Recovery files permet de conserver file et rapport ensemble pour les rouvrir et examiner plus tard, sans démarrage automatique.

Le raccourci Explorateur Send To facultatif ouvre uniquement les chemins à examiner. Il ne démarre pas la copie, ne sélectionne pas de destination et ne remplace pas les commandes Copy/Move de Windows. Supprimez le raccourci avant de déplacer l'application portable.

## Ligne de commande

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

Retirez `--preview` pour copier. Répétez `--source` ou `--destination` si nécessaire. La CLI accepte aussi files JSON, rapports et relance des échecs avec rapport correspondant.

## Limites

Copie uniquement : pas de déplacement, remplacement de fichiers existants ou reprise à l'intérieur d'un fichier interrompu après fermeture. Les chemins locaux des files/rapports restent privés. Liens/jonctions/reparse points, flux NTFS nommés et attributs de stockage non pris en charge sont refusés ; ACL, propriétaire et autres métadonnées ne sont pas certifiés. Consultez la fidélité NTFS ; ce n'est pas un outil certifié de sauvegarde ou synchronisation.

Beta 3 a passé les tests réels Explorateur, copie/conflits, récupération des seuls échecs et clavier à 100 %. Aperçu sans écriture et focus vérifiés à 125 %, 150 % et 175 %. À 200 %, les contrôles principaux tenaient dans l'environnement de test ; clavier complet et Narrator non qualifiés.

[Guide de bureau (anglais)](../DESKTOP.md) · [Fidélité NTFS](../NTFS-FIDELITY.md) · [Manuel complet](../../README.md) · [Feuille de route](../../ROADMAP.md) · [MIT](../../LICENSE)

<!-- Source: Fluxit Copier main daad7b9d019f62711935861b230cf3fad463d6aa and README pilot; machine translated, review pending. -->

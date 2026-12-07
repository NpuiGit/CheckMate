# Contribuer à CheckMate

Merci de proposer vos modifications par **pull request** : la branche `main` n'accepte pas de push direct.

1. Créez une branche depuis `main` (`fix/…`, `feat/…`).
2. Vérifiez que le projet compile : `cargo build --release` (et pour Windows :
   `cargo build --release --target x86_64-pc-windows-gnu`, voir `packaging/README.md`).
3. Si la modification se voit dans l'application, ajoutez une ligne dans la section
   « ## Nouveautés » du `README.md` (en français) et, si possible, une capture dans la PR.
4. Textes de l'interface : écrivez-les en français dans le code et ajoutez leur traduction anglaise
   dans `src/i18n_en.rs`.
5. Ouvrez la PR vers `main` en remplissant le modèle.

Chaque PR doit être relue et approuvée (par Npui ou par Claude à sa demande) avant d'être fusionnée.

Les versions sont publiées par le mainteneur : `version` de `Cargo.toml`, section « Nouveautés » du README,
puis tag `vX.Y.Z` ou lancement manuel de l'Action « Release ».

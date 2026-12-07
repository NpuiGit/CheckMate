# CLAUDE.md

Les règles communes à tous les agents sont dans AGENTS.md :

@AGENTS.md

## Spécifique à Claude Code

- Sessions dans le cloud : la session propose une branche au nom généré (`claude/<mots>-<code>`).
  **Ne l'utilisez pas** : le mainteneur vous autorise ici à créer et pousser à la place une branche
  `<type>/<sujet>` (ex. `fix/metadata-scroll`) depuis `origin/main`, avec `git push -u origin <branche>`.
  Ne poussez rien sur la branche générée. N'ouvrez une PR que si on vous le demande.
- L'environnement cloud n'a ni écran ni Windows : `cargo build` et `cargo test` y marchent, mais l'interface,
  le son, le glisser-déposer vers l'Explorateur et le rendu GPU ne peuvent pas y être essayés. Dites-le dans la PR.
- Relecture d'une PR à la demande du mainteneur : commentez (problèmes, suggestions), sans approuver.
- Fusion d'une PR, tag, Release : seulement dans les conditions de la section « Fusion et publication » d'AGENTS.md
  (le mainteneur suit la session et le demande explicitement). Dans le cloud, `gh pr merge` est refusé : passez par
  `gh api -X PUT repos/NpuiGit/CheckMate/pulls/<n>/merge -f merge_method=squash`.

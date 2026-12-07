# CLAUDE.md

Les règles communes à tous les agents sont dans AGENTS.md :

@AGENTS.md

## Spécifique à Claude Code

- Sessions dans le cloud : travaillez sur la branche `claude/…` indiquée par la session, poussez-la avec
  `git push -u origin <branche>`, et n'ouvrez une PR que si on vous le demande.
- L'environnement cloud n'a ni écran ni Windows : `cargo build` et `cargo test` y marchent, mais l'interface,
  le son, le glisser-déposer vers l'Explorateur et le rendu GPU ne peuvent pas y être essayés. Dites-le dans la PR.
- Relecture d'une PR à la demande du mainteneur : commentez (problèmes, suggestions), sans approuver ni fusionner.

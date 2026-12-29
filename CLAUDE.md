# Consignes pour les agents qui travaillent sur Binome

- Langue : français (code commenté en français, messages de commit en français).
- **Toujours écrire les tests avant le code** : d'abord un test qui échoue, ensuite le code qui le fait passer.
- Chaque changement garde verts : `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all`, `cd web && npm run check && npm test`, le test navigateur (`npm run e2e`) et les tests par mutation sur ce qui a changé (`cargo mutants --in-place --in-diff`, `npx stryker run --mutate …`) ; la mutation complète tourne la nuit en CI (celle de Rust en douze nuits). Sur une PR, la CI ne remute pas un mutant déjà tué dont la fonction n'a pas changé : un test affaibli ou supprimé ne s'y voit pas, le vérifier en local. Voir la section « Tests » du README.
- Un mutant survivant se tue par un test. S'il est vraiment équivalent, le marquer avec la raison (`// Stryker disable next-line …`, `#[mutants::skip]`).
- Le dépôt est en SHA-256 : `actions/checkout` ≥ v6.0.3 en CI.
- Un texte montré à l'humain ou lu par un agent s'écrit en français dans `tr`/`trn` (web) ou `tr!`/`trn!`/`texte!` (Rust), jamais en dur, avec sa traduction anglaise au catalogue. Voir docs/langues.md et docs/glossaire.md.

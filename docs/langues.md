# Les langues de Binome

Binome parle français et anglais, et d'autres langues peuvent s'ajouter. Il en
parle une seule à la fois : la page, les messages du moteur et ce que lisent les
agents.

## 1. Écrire un texte

**Le français s'écrit dans le code** et sert de clé. Un texte que l'humain ou un
agent lira passe par `tr` ; rien d'autre à faire, pas d'identifiant à inventer.

Interface (`web/src/langues/langue.ts`) :

```tsx
tr("Rien à lire.")
tr("« {nom} » est sauvegardé.", { nom: p().nom })
trn(n, "{n} fichier", "{n} fichiers")                 // accordé, et {n} écrit à la façon de la région
fragments(tr("Voir <a>le guide</a>."))                // un lien au milieu d'une phrase
new Date().toLocaleDateString(region())               // jamais "fr-FR" en dur
```

Moteur (`crates/binome-langue`, dépendance `binome-langue.workspace = true`) :

```rust
tr!("Rien à lire.")                                   // &'static str
tr!("Au plus {MAX} Mo, « {} » en fait {taille:.1}.", nom)   // String, comme format!
trn!(liste.len(), "{n} fichier", "{n} fichiers")      // String
const AIDE: &str = texte!("Rien à lire.");            // une constante : marquée ici,
dire(AIDE)                                            // traduite là où elle sert
```

- Une phrase entière par texte : jamais de morceaux collés, ni de
  `n > 1 ? "s" : ""`. L'ordre des mots change d'une langue à l'autre.
- Deux sens pour un même mot : `tr("Pousser||git")`. Ce qui suit `||` n'est
  jamais montré.
- Un texte à montrer ne se compare pas et ne s'enregistre pas comme valeur : on
  compare un code (`"erreur"`), on traduit à l'affichage.
- Pas de `tr` pour les identifiants : noms d'outils, champs JSON, sujets,
  fichiers, `tracing::…` (le journal technique reste en français).
- Un mot de la machine que l'outil prend pour un texte se marque sur la ligne
  d'avant : `// pas-un-texte : nom de police`.

## 2. Traduire

Les catalogues : `web/src/langues/en.json` et
`crates/binome-langue/langues/en.json`, une ligne par clé, triées ; un pluriel
est `{ "one": …, "other": … }` sous la forme au singulier. Les mots se
choisissent dans [glossaire.md](glossaire.md).

Deux outils font le même travail, l'un pour `web/`, l'autre pour `crates/` :

```bash
cd web && npm run textes -- liste|remplacer|manquants en|ajouter en f.json|verifier|reste
cargo run -q -p binome-langue --example textes -- liste|remplacer|…
```

- `manquants en` rend les clés à traduire, `ajouter en f.json` les range dans le
  catalogue après avoir vérifié les `{noms}` et les balises ;
- `remplacer <fichiers>` met les cas simples d'un fichier dans `tr` ;
- `reste.json` note combien de textes en dur il reste par fichier : ce nombre ne
  peut que baisser. `npm test` et `cargo test -p binome-langue` échouent si un
  texte en dur s'ajoute, s'il manque une traduction ou si une clé ne sert plus,
  et disent quoi faire.

## 3. Choisir la langue

- Au lancement, celle des réglages (`language`), sinon l'anglais.
- Sans réglage, le premier navigateur qui ouvre Binome la fixe : la première de
  son `Accept-Language` que Binome parle. Un second appareil ne la change pas,
  car les agents suivent la même langue.
- Le réglage « Langue de Binome » (rubrique Général) la change et recharge la
  page. Ce qui est déjà écrit dans un projet reste comme il est.
- Le moteur écrit la langue dans `<html lang>` ; `web/src/entree.ts` charge le
  catalogue avant tout le reste, ce qui permet `tr` dans une constante de module.
- En Rust, une constante ou un `LazyLock` ne doit pas garder un texte traduit :
  la langue peut changer pendant que le moteur tourne.
- Les nombres et les dates suivent la région du navigateur si elle parle la
  langue (`en-GB`), sinon `en-US` ou `fr-FR`.
- Tant qu'aucune langue n'est posée (les tests), tout est en français.

## 4. Ajouter une langue

1. Une ligne dans `LANGUES`, en Rust (avec sa règle d'accord) et en TypeScript.
2. Ses deux catalogues, remplis avec `manquants <code>` et `ajouter <code>`.
3. Les noms propres dans [glossaire.md](glossaire.md).

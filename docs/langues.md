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

- Au lancement, celle des réglages (`language`), sinon celle du système (`LANG`)
  si Binome la parle, sinon l'anglais.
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
4. Une traduction par source livrée (§ 5) et un catalogue par bibliothèque de
   carte ; les tests nomment ce qui manque.

## 5. Cartes et modèles

Ce qui est livré en données suit la même règle : le français est la source, et
sa traduction est un fichier à côté.

| Source | Traduction |
| --- | --- |
| `binome-core/livres/<id>/` (carte et modèle) | `en.json` dans le même dossier |
| `binome-core/projets/<id>.json`, `binome-flux/livres/<id>.json` | `en/<id>.json` |
| `echanges.json`, `modeles.json` (voix), `reseau-listes.json` | `….en.json` |
| `guide.md`, `consigne.md` | `….en.md`, mêmes titres et mêmes extraits de code |
| `atelier/gabarit/`, `atelier/banc/` | `gabarit/en/`, `banc/en.json` |

- Un catalogue a le français pour clé, comme les autres. **Un identifiant ne se
  traduit jamais** : id, `nom` d'un paramètre, `valeur` d'un choix, sujet, clé
  d'état, nom d'outil. `binome_langue::donnees` sait quels champs JSON sont des
  textes ; un champ nouveau s'y ajoute.
- `livres()` rend le contenu dans la langue du moment (`ParLangue` : une liste
  par langue). `livres_en("en")` sert aux tests.
- **Le code et le manifeste d'une carte livrée sont les mêmes dans toutes les
  langues** : son `en.json` part dans `manifeste.textes`, et la carte se
  traduit à l'affichage. Une carte déjà posée suit donc la langue, et son
  empreinte ne bouge pas. Ses paramètres et son titre, eux, sont écrits à la
  création et restent comme ils sont.
- Dans `carte.js` d'un modèle livré, le texte s'écrit sur place, entre
  guillemets doubles : `binome.texte("Ajouter une ligne")`,
  `binome.accord(n, "{n} pièce", "{n} pièces")`. Le test
  `every_shipped_text_has_its_translation` les y trouve, vérifie les `{noms}` et
  dit quel fichier compléter. Un texte de `carte.html` tient sur une ligne ; le
  contenu d'un `<textarea>` ne se traduit pas ; un `<option>` traduit porte
  `value`.
- Pour une carte d'agent ou de plugin : [sdk-cartes.md](sdk-cartes.md) § 4.

Le pont, les bibliothèques des cartes (`web/src/bibliotheques/`) et la page de
l'écran se construisent à part : ils n'importent pas `langues/en.json`, qui
pèserait dans chaque carte. Chacun a son petit catalogue à côté de lui
(`donnees.en.json`, `pont.en.json`…), lu par `web/src/langues/petit.ts` :

```ts
import { region, traducteur } from "../langues/petit";
import en from "./donnees.en.json";
const { texte, accord } = traducteur({ en });
texte("Ligne {n} illisible.", { n: 3 })
```

`npm run textes -- verifier` et `npm test` contrôlent aussi ces catalogues.

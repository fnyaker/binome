# Du Rust dans les cartes et les flux

Une carte dont le calcul est lourd peut porter un module Rust. Binome le compile
en WebAssembly dans un conteneur, et la page l'appelle comme du JavaScript. Une
étape de flux peut aussi être un programme Rust.

## 1. Une carte avec du Rust

Le plus court : « Modèle », puis **Rust (vierge)**. Ou bien l'onglet **Rust** de
l'éditeur d'une carte, « Commencer un module ». Un agent donne `rust` à
`creer_carte`, et le corrige avec `modifier_carte` (`remplacements`, champ
`rust`).

```rust
use binome::{Json, objet};

fn moyenne(entree: Json) -> Json {
    let v = entree["valeurs"].nombres();
    objet! { "moyenne" => v.iter().sum::<f64>() / v.len().max(1) as f64 }
}

binome::exporter!(moyenne);
```

```js
const calcul = await binome.rust();
calcul.moyenne({ valeurs: [1, 2, 3] }); // { moyenne: 2 }
```

**Thermique**, l'autre modèle livré, montre un vrai calcul : la chaleur dans une
plaque, jusqu'à 9 216 mailles recalculées à chaque image.

Les deux modèles sont livrés compilés : ils marchent sans Podman ni Docker. Il
faut l'un des deux dès qu'on change leur Rust.

## 2. Compilation et erreurs

Un module se compile quand son code est appliqué, ou quand on montre la carte
s'il manque. La première fois, préparer l'image prend quelques minutes.

| L'en-tête de la carte dit | Sens |
| --- | --- |
| « Rust : compilation… » | en cours ; la carte montre l'ancien module, s'il y en a un |
| « Rust : 2 erreurs » | un clic les montre : fichier, ligne, colonne, message et conseil du compilateur |
| « Rust : pas compilé » | rien n'a pu être lancé, et pourquoi (pas de conteneur, crate non permise…) |
| rien | le module est prêt |

- La carte garde le **dernier module qui marchait**, même après un redémarrage.
- « Compiler encore » relance. Dans l'éditeur, une erreur mène à sa ligne.
- L'agent qui a écrit la carte est prévenu des erreurs, comme de celles de son
  JavaScript (`erreurs_carte`, `lire_carte`).
- La carte ne se recharge que pour un module différent.

Le compilateur tourne dans l'image des recettes ([apercu.md](apercu.md)), sans
réseau, sans secret et sans le dossier du projet ; les sources y sont en lecture
seule. Une compilation à la fois, dix minutes au plus, un module de 8 Mio au plus.

Les compilations se gardent par projet. Au-delà du réglage « Compilations Rust :
place gardée » (2 048 Mio), la suivante repart de zéro. Les quarante derniers
modules restent aussi, pour revenir en arrière sans recompiler.

## 3. La crate `binome`

Fournie par Binome, sans dépendance.

| Appel | Effet |
| --- | --- |
| `binome::exporter!(f, g)` | rend ces fonctions à la page ; chacune prend un `Json` |
| `Json`, `objet! { "a" => 1 }` | lire (`v["a"].nombre()`, `.texte()`, `.nombres()`) et écrire du JSON |
| `binome::etat::lire(cle)`, `ecrire(cle, valeur)` | l'état partagé de la carte |
| `binome::parametre(nom)` | un paramètre du modèle |
| `binome::bus::emettre(sujet, v)`, `ecouter(sujet, "f")` | le bus ; `f`, exportée, reçoit chaque événement |
| `binome::fichiers::lire(chemin, "f")`, `ecrire(chemin, texte, "f")` | un fichier de texte ; `f` reçoit la suite |
| `binome::journal(texte)` | une ligne dans la console |

Une fonction rend du JSON, un nombre, un texte, ou un tableau `Vec<f64>`,
`Vec<f32>` ou `Vec<u8>`, qui arrive dans la page en tableau typé, sans passer
par du JSON. Le module a les droits de sa carte, pas un de plus
([cartes.md](cartes.md) § 6).

Deux pièges : `usize` n'a que 32 bits dans la page, `n * n` peut y déborder ; et
un module qui panique ne sert plus jusqu'au rechargement de la carte (le message
dit où).

## 4. Crates permises

Aucune au départ. Réglages, rubrique Cartes, « Crates permises » (de
l'application ou du projet) : on coche celles que Binome connaît, avec leur
licence, ou on en écrit d'autres, une par ligne (`rand@0.9`, avec une option :
`serde@1+derive`).

La carte dit ensuite lesquelles elle prend : les boutons au-dessus de son code,
ou `"crates": ["glam"]` dans son manifeste. Une crate se télécharge une fois, par
le réseau filtré du projet, avant une compilation qui, elle, n'a pas de réseau.

## 5. Une étape de flux en Rust

Dans une étape « Script », le langage **Rust** : `code` est un `main.rs`.

```rust
fn main() {
    let e = binome::entree();
    binome::rendre(e["precedent"]["prix"].nombre().unwrap_or(0.0) * 1.2);
}
```

Le programme se compile au premier passage, puis se garde (les quarante derniers
servis, par projet). Il tourne dans un conteneur, sans réseau, sans secret et sans
les fichiers du projet : il ne voit que son entrée. Pour lire un fichier, une étape
« Lire » avant lui. Une erreur du compilateur est l'erreur de l'étape.

## 6. Des logiciels Rust d'ailleurs

La carte Aperçu ([apercu.md](apercu.md)) reconnaît dans un projet, et propose
une recette sans rien y changer :

| Trouvé | Logiciel | Licence |
| --- | --- | --- |
| `book.toml` | [mdBook](https://rust-lang.github.io/mdBook/) 0.5.4, un livre en Markdown | MPL-2.0 |
| `Trunk.toml`, ou `data-trunk` dans `index.html` | [Trunk](https://trunkrs.dev) 0.22.3, une application Rust pour le navigateur (Leptos, Yew, egui, Bevy…) | MIT ou Apache-2.0 |

La recette installe l'outil la première fois (`cargo install`, plusieurs
minutes), dans le dossier gardé du projet. Trunk télécharge `wasm-bindgen` depuis
GitHub : la liste « GitHub » du réseau doit être permise.

Regardés et laissés de côté : ArtCraft (une application de bureau, sans page à
montrer), Rerun (il lui faut deux ports, un aperçu n'en ouvre qu'un), tinymist
(pas de programme sur crates.io) et typst-cli (il ne sert que son export HTML).

## 7. Refaire les modules livrés

Après un changement dans `crates/binome-core/livres/*/carte.rs` ou dans
`crates/binome-carte` :

```sh
rustup target add wasm32-unknown-unknown
cargo run -p binome-core --example modules-livres
```

La commande écrit `carte.wasm` et `carte.empreinte`. Un test compare l'empreinte
aux sources et au module : l'oubli se voit, sans rien compiler.

## 8. Ce que la page calcule elle-même

Mesuré le 27 décembre 2026 (Node 22, le V8 de Chromium, Xeon à 2,3 GHz ; la médiane de
neuf passages) :

| Calcul | Durée |
| --- | --- |
| Comparer deux images de 1920 × 1080, avant | 117 à 174 ms |
| la même, en WebAssembly, copies comprises | 26 ms |
| la même, dans la page, sans un tableau par pixel | 34 ms |
| Différences de 10 000 lignes, 1 % changées | 3 ms |
| Différences de 10 000 lignes, 5 % changées | 111 ms |
| Tableur : chercher dans 50 000 lignes | 72 ms |
| Tableur : trier 50 000 lignes par nombre | 53 ms |
| Tableur : trier 50 000 lignes par texte | 252 ms |
| Lire 14 000 lignes de Markdown | 29 ms |
| Palette, 5 000 entrées | 1 ms |
| Liens de 1 000 cartes | 1 ms |
| Minicarte de 1 000 éléments | 0,5 ms |

**Rien n'est passé en WebAssembly.** Seule la comparaison d'images y était
essayée, la plus favorable (des nombres, pas de texte) : réécrite sans allouer,
la page fait presque aussi bien, sans module à charger. Les autres sont courts, ou
travaillent sur du texte, qu'il faudrait copier et réencoder dans les deux sens ; le
tri par texte passe son temps dans l'ordre français du navigateur, que WebAssembly
n'a pas. Ces deux derniers points sont un raisonnement, pas une mesure.

## Limites

- Les tests passent par un faux Cargo. Le script de compilation a été essayé à la
  main avec un vrai Cargo, hors conteneur (les exemples de cette page, une faute,
  et `glam` téléchargée). La compilation en conteneur, et les recettes mdBook et
  Trunk, restent à essayer sur un PC qui a Podman ou Docker.
- Pas de fil d'exécution à part : un module calcule dans le fil de sa
  page. Un calcul long se découpe en morceaux.
- Les messages du compilateur restent en anglais.

## Tests

`cargo test -p binome-carte`, `cargo test -p binome-core --test thermique --test
modules_livres`, `cargo test -p binome-server --test chat rust`,
`web/src/cartes/module-rust.test.ts`, `web/src/rust.test.ts` et
`web/e2e/rust.spec.ts`. Aucun ne lance `cargo build` : le script de compilation est
le vrai, Cargo est faux (`web/e2e/harnais/rust`).

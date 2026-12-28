# Partage des fichiers entre fils

Chaque fil travaille dans son propre dossier. À chaque étape finie, son travail
entre dans le projet, et il reçoit celui des autres. C'est Git qui réunit, dans
un dépôt propre à Binome.

État : la crate `binome-partage` est écrite et testée, pas encore branchée. Rien
ne change dans l'application tant que les fils ne s'en servent pas ; les copies
de travail ([copies.md](copies.md)) restent en place.

## 1. Ce que fait un partage

1. **Relever le projet.** L'humain et ses programmes y écrivent aussi.
2. **Photographier le dossier du fil.**
3. **Réunir.** Deux changements à des endroits différents d'un même fichier se
   mélangent.
4. **Poser le résultat** dans le projet, puis dans le dossier du fil.

- **Conflit.** Changé des deux côtés au même endroit : rien n'entre dans le
  projet. Le second à partager reçoit les deux versions entre des marques, les
  règle et partage de nouveau. Un fichier où il reste des marques n'entre pas.
  Un fichier impossible à mélanger (une image, un fichier effacé d'un côté)
  garde la version du fil, qui est prévenu.
- **Rien n'est écrasé.** Avant d'écrire, chaque fichier est comparé à ce que le
  dépôt en sait. S'il a changé entre-temps, rien n'est écrit et l'opération
  recommence, trois fois au plus.

## 2. Ce qui ne part pas

| Motif | Exemple |
| --- | --- |
| Ignoré | `.gitignore`, `node_modules`, `target` |
| Trop gros | plus de 50 Mio (réglable) ; 2 Gio pour tout le dossier |
| Secret | `.env`, `*.pem`, ou un fichier qui contient une valeur du coffre |
| Lien | un lien qui sort du dossier |
| Nom, illisible, spécial | un nom avec `\`, un fichier sans droit de lecture, un tube |

La liste est rendue à chaque sauvegarde, pour la montrer avant d'éteindre une
machine. Un fichier déjà partagé qui entre dans un de ces cas garde sa dernière
version partagée : il ne passe jamais pour effacé. Les dossiers vides ne
partent pas non plus.

## 3. Changer de machine

- `sauver` garde l'état d'un fil, même au milieu d'un tour, et rend son id.
- `connus` dit ce que l'autre machine a déjà ; `envoyer` écrit dans un flux
  d'octets seulement ce qui manque. Le connecteur transporte ce flux : ni
  adresse, ni SSH.
- `recevoir` vérifie tout, puis rend l'id de l'état arrivé. Le même des deux
  côtés : tout est là. Un flux coupé ou abîmé ne change rien.
- `refaire` recrée le dossier et le fil continue. `reunir` se fait là où est le
  projet, `avancer` là où est le dossier.
- **Machine arrêtée de force.** Son état arrive plus tard, à part
  (`Arrivee::Reste`). `restes` liste ce que le fil n'a pas, en disant ce qu'il a
  aussi changé depuis ; `recuperer` le mélange à son dossier, avec des marques
  s'il le faut, et `oublier_restes` l'abandonne.

## 4. Sécurité

- Git ne tourne jamais dans un dossier où un agent écrit : ni sa configuration,
  ni ses crochets, ni ses filtres ne sont lus. Binome lit et écrit lui-même les
  fichiers, sans suivre de lien.
- Le dépôt est hors de portée des agents, et sans rapport avec celui de
  l'utilisateur, dont le `.git` n'est jamais touché.
- Ce qui arrive d'une autre machine est vérifié : objets complets, taille
  bornée, chemins sûrs, liens qui restent dans le dossier.

## 5. Mesures

Sur le code de Binome (28 décembre 2026, 4 cœurs, `cargo run --release -p
binome-partage --example mesurer -- <dossier>`) : ouvrir un fil 1 s, le sauver
sans changement 0,08 s, partager un fichier 0,4 s, refaire son dossier sur une
autre machine 0,2 s. L'état entier pèse 4 Mo ; ensuite, un petit fichier changé
part en 475 octets.

## 6. Limites connues

- L'opération est bloquante et une seule passe à la fois par projet.
- Dépendances installées et fichiers fabriqués ne suivent pas : un fil neuf les
  refait.
- Lire et écrire sans suivre de lien existe aussi dans `binome-server`
  (`code/disque.rs`) : à réunir quand la fin du plan sera dans `main`.
- Essayé entre deux dépôts d'une même machine, pas encore entre deux vraies.
- Il faut Git 2.38 ou plus.

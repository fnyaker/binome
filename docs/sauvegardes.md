# Sauvegardes et format des projets

Aucun projet perdu : Binome copie chaque projet tout seul, relit la copie, et
sait la remettre en place. Un projet ancien s'ouvre toujours ; un projet plus
récent que Binome s'ouvre en lecture seule, sans être touché.

Pour donner un projet à quelqu'un ou le porter sur un autre PC, un seul fichier
suffit : voir [partage.md](partage.md).

## 1. Ce qui est sauvegardé

Un dossier ordinaire par sauvegarde, lisible sans Binome :

```text
~/Binome/sauvegardes/<id du projet>/
  2026-12-22T06-30-05Z-automatique/
    sauvegarde.json   projet, date, raison, format, nombre de fichiers, taille
    project.json      les réglages du projet
    projet.loro       le canevas et les documents
    journal.sqlite    la conversation, l'historique, l'audit
    historique.sqlite les conversations importées, s'il y en a (historique.md)
    images/           les images jointes aux messages
    espace-agents/    les fichiers du projet
```

- Le journal est copié par SQLite (`VACUUM INTO`) : la copie est cohérente même
  pendant qu'un agent écrit.
- Un fichier de même taille et de même date que dans la sauvegarde précédente
  est un **lien physique** vers elle : il ne prend pas de place, et effacer une
  sauvegarde ne touche pas les autres. Rien n'est jamais lié au projet
  lui-même. Sur un disque sans liens, le fichier est copié.
- Les liens symboliques sont copiés tels quels, jamais suivis.
- `node_modules`, `target`, `.venv`, `venv`, `__pycache__` et `.cache` sont
  laissés de côté (réglage « Jamais sauvegardés ») : ils se reconstruisent.
- Un fichier illisible est nommé dans la fiche, il n'arrête pas la sauvegarde.
- **La copie est relue** avant d'être gardée : index, document et journal. Un
  projet abîmé ne produit donc pas de sauvegarde et ne pousse pas les bonnes
  dehors ; l'erreur s'affiche dans les Réglages.

Pas sauvegardés : les secrets (ils restent dans le trousseau du système), les
réglages de l'application, un dossier de travail choisi hors de Binome et les
dossiers supplémentaires.

## 2. Quand

| Raison | Quand | Retirée toute seule |
| --- | --- | --- |
| `automatique` | toutes les 24 h, si le projet a changé | oui |
| `manuelle` | bouton « Sauvegarder maintenant » | non |
| `conversion` | juste avant un changement de format | non |
| `avant-restauration` | juste avant de restaurer | non |

Le planificateur regarde toutes les dix minutes ce qui est dû, un projet après
l'autre. Après une sauvegarde, restent : celles des dernières 24 h, la dernière
de chacun des 7 derniers jours sauvegardés, la dernière de chacune des 4
dernières semaines sauvegardées. Un projet laissé un an garde les siennes.

Réglages (rubrique « Dossiers et sauvegardes ») : intervalle et fichiers du projet, que
chaque projet peut remplacer ; dossier, durées et noms exclus. Le dossier ne
peut pas être dans celui des projets, et ne peut pas être partagé avec un
agent.

Les versions des fichiers (`versions/`, voir [code.md](code.md)), les versions
montrées (`apercus/`, voir [apercu.md](apercu.md) § 6) et les copies de travail
des agents (`copies/`, voir [copies.md](copies.md)) n'y entrent pas ; restaurer un projet garde celles qu'il a.
Les documents convertis (`conversions/`, voir [fichier.md](fichier.md) § 5) se refont : ils n'y entrent pas.
L'index des connaissances (`connaissances/`, voir [connaissances.md](connaissances.md) § 2) non plus.

## 3. Restaurer

« Restaurer » remplace le projet en un clic, et se rattrape :

1. la sauvegarde est relue, puis recopiée à côté du projet (rien n'est encore
   remplacé) ;
2. l'état du moment est sauvegardé (`avant-restauration`), sauf s'il est trop
   abîmé pour l'être ;
3. le projet se ferme (les agents s'arrêtent, les fenêtres ouvertes sont
   prévenues), son dossier part dans la corbeille pour 30 jours et la copie
   prend sa place d'un seul renommage.

« Annuler cette restauration », affiché aussitôt après, remet l'état sauvegardé
à l'étape 2.

Un projet supprimé reste dans la liste et revient de la même façon. Une
sauvegarde faite sans les fichiers du projet laisse ceux d'aujourd'hui.

## 4. Format des projets

`project.json` porte un numéro (`format`, absent : 1). À l'ouverture d'un projet
plus ancien, Binome le sauvegarde (`conversion`), applique les conversions l'une
après l'autre (`crates/binome-store/src/format.rs`), puis écrit le nouveau
numéro. Sans sauvegarde possible, rien n'est converti et l'ouverture échoue.
Une conversion coupée repart du début sans erreur.

| Format | Changement |
| --- | --- |
| 1 | les projets d'avant le numéro |
| 2 | le numéro ; la colonne `context` des messages |

**Changer le format** : copier un projet du format en cours dans
`crates/binome-store/tests/formats/v<N>/`, augmenter `FORMAT_ACTUEL`, ajouter la
conversion. `tests/formats.rs` échoue s'il manque un modèle, et ouvre un projet
de chaque version passée. Ajouter une table, un champ facultatif ou un réglage
ne change pas le format.

**Un projet plus récent** (`format` plus grand) s'ouvre en lecture seule : un
bandeau le dit, le document refuse toute modification, le journal est lu dans
une copie en mémoire, et ses agents restent arrêtés comme ceux d'un projet
archivé.

## 5. API

| Route | Effet |
| --- | --- |
| `GET /api/sauvegardes` | `{ dossier, projets: [{ id, nom, existe, sauvegardes, erreur }] }` |
| `POST /api/projects/{id}/sauvegardes` | sauvegarde maintenant |
| `POST /api/sauvegardes/{id}/{nom}/restaurer` | restaure, rend le projet |
| `DELETE /api/sauvegardes/{id}/{nom}` | efface une sauvegarde |

Les agents n'ont aucun outil pour les sauvegardes.

## Limites

- Tout est sur le même disque par défaut : choisir un dossier sur un autre
  disque protège aussi d'une panne.
- Les secrets et les réglages de l'application ne sont pas sauvegardés. Les
  valeurs des secrets d'un projet s'effacent avec lui, 30 jours après sa
  suppression : une sauvegarde restaurée plus tard n'en a que les noms.
- Un agent qui tourne sur le PC sans conteneur a les droits de l'humain : il
  peut atteindre le dossier des sauvegardes.

# Mode tournoi (chantier 16)

La même tâche à plusieurs modèles en même temps. On compare ce qu'ils ont fait,
ce que cela a coûté et le temps mis, puis on garde un travail.

## 1. Pour l'humain

La carte se pose par « + Modèle », « Tournoi ».

- **Préparer** : la tâche, de deux à six modèles (le même peut y être deux fois,
  avec un autre effort), et qui départage. Ce qu'on prépare reste dans la carte.
- **La course** : chaque modèle travaille dans sa copie du projet
  ([copies.md](copies.md)). La carte montre ce qu'il fait, puis son temps, son
  coût, ses jetons, ce qu'il en dit et ses fichiers changés. Un fichier s'ouvre
  en différence, et se compare chez les autres d'un geste.
- **Garder ce travail** : il entre dans le projet, en une version. « Annuler ce
  choix » la défait. S'il touche les mêmes lignes qu'un changement fait entre
  temps, rien n'entre : la copie se met à jour dans la carte Code, « Copies ».
- **Les autres copies** restent jusqu'à ce qu'on les efface.
- **Qui départage** : « Moi seul » ; « Un agent neuf compare » (le flux livré
  « Départager ») ; ou un flux du projet. Le juge donne un avis, l'humain
  décide. La case « Son choix entre aussitôt dans le projet » est éteinte.

Chaque modèle fait tout le travail : les coûts s'ajoutent. Ils comptent dans les
budgets du projet ([couts.md](couts.md)). Un modèle de secours fausserait la
comparaison : les coureurs n'en ont pas.

Seul l'humain lance un tournoi. Un agent peut poser la carte et proposer la
tâche dans son message.

## 2. Son propre juge

Un flux du projet qui prend deux entrées, `tache` et `travaux` (le texte de ce
que chacun a changé, numéroté), et rend un objet `{ "choix": 2, "raison": "…" }`.
`choix` est le numéro du travail, ou le nom de son modèle. Un juge qui échoue ou
ne choisit pas laisse le choix à l'humain.

## 3. État de la carte

Clé `tournoi`, écrite par le moteur seul :

```
{ etat: "court" | "juge" | "fini", consigne, juge, seul,
  coureurs: [{ id, nom, harness, model, effort,
               etat: "court" | "fini" | "echec" | "arrete",
               dit, message, dureeMs, somme }],
  avis: { coureur, raison } | null, choisi: id | null }
```

Clé `preparation`, écrite par la page : `{ consigne, coureurs, juge, seul }`.

Supprimer la carte arrête la course. Binome fermé pendant une course : à la
réouverture, ceux qui couraient sont « arrêtés », leur copie reste.

## 4. Routes

| Route | Effet |
|---|---|
| `POST /api/projects/{id}/tournois/{carte}` | lance : `{ consigne, coureurs: [{ harness, model?, effort? }], juge?, seul? }` |
| `DELETE /api/projects/{id}/tournois/{carte}` | arrête la course ou le juge |
| `POST /api/projects/{id}/tournois/{carte}/choisir` | garde un travail : `{ coureur, sceau? }`, rend les fichiers repris |

## 5. Moteur et page

`binome-server/src/tournois.rs`, le flux `binome-flux/livres/departager.json`, le
modèle `binome-core/livres/tournoi`. Page : `TournoiVue.tsx`, calculs dans
`tournoi.ts`.

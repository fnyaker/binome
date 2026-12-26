# Qualité des tests

Des tests verts ne disent pas qu'ils attrapent les bugs. Binome lit donc les
tests du projet chaque fois qu'un agent montre une version (voir
[apercu.md](apercu.md) § 6), garde l'histoire de leurs passages, et te demande
avant d'en perdre un.

## 1. Tests retirés ou changés

La référence est la dernière version que tu as trouvée « Bonne » et dont les
tests ont réussi. Depuis elle, Binome relève :

- les tests retirés ;
- les tests mis de côté (`#[ignore]`, `skip`, `xfail`…) ;
- les vérifications retirées ou changées : une valeur attendue qui passe de 12 à
  13 se voit.

La carte Aperçu les montre, avec le bouton « C'est voulu ». Sans ce clic, la
version n'est jamais « Prête à commiter », même si tous ses tests passent, et
l'agent est invité à remettre ce qui n'aurait pas dû changer. Ajouter des tests,
ou en déplacer un dans un autre fichier sans le changer, ne demande rien.

Le réglage « Te demander avant de retirer ou changer un test » (`testsGuard`,
oui par défaut, application puis projet) coupe cette demande.

## 2. Tests creux, tests instables

- **Creux** : un test sans aucune vérification est compté et nommé. C'est une
  lecture du texte, sans lancer le test : elle peut se tromper, elle ne bloque
  donc rien.
- **Instable** : les mêmes fichiers ont donné deux résultats différents. La carte
  Aperçu le dit, et l'agent est chargé de réparer ce test.

## 3. Bugs échappés

Dans « À changer », coche « C'est un bug » : l'agent doit d'abord écrire un test
qui échoue à cause de lui, puis corriger, puis appeler `noter_bug` avec le nom du
test et ce qui avait manqué (exemple, valeur limite, parcours, image, délai…).

## 4. La carte Qualité

« + Modèle » puis « Qualité » (`manifeste.qualite`). Une par projet suffit. Elle
montre le nombre de tests, ceux qui semblent creux, les résultats instables, les
bugs échappés, la durée des 40 derniers passages, et ce qui manquait le plus aux
tests. Elle se met à jour seule.

## 5. Rangement et API

`<projet>/apercus/qualite.json` (300 passages et 300 bugs au plus) et
`<projet>/apercus/tests.json` (les tests de référence). Ils n'entrent pas dans
les sauvegardes, comme les versions montrées.

- `GET /api/projects/{id}/qualite` : `{ mesures, bugs }` ;
- `POST /api/projects/{id}/apercus/{version}/accepter` : « C'est voulu ».

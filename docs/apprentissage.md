# Apprendre en travaillant

L'humain apprend sur son propre projet, et c'est lui qui juge. Tout est fait de
cartes, de flux et de réglages ; rien de tout cela ne tourne ni ne coûte de jetons
avant qu'on l'allume.

## 1. Réglages

Pour l'application, un projet ou un agent (rubrique « Apprentissage », ou
« Comportement » d'un projet) :

| Réglage | Défaut | Ce que l'agent reçoit dans sa consigne |
| --- | --- | --- |
| Explications des agents (`explainLevel`) | `off` | `short` : une phrase par choix ; `detailed` : la raison, l'autre option, le prix ; `beginner` : pas à pas, mots définis, calcul montré |
| Essaie d'abord (`tryFirst`) | `false` | demander à l'humain sa proposition avant de donner la sienne |
| Badge de confiance (`confidenceBadge`) | `false` | finir par une ligne : confiance, incertitude, sources (§ 5) |

Un changement est dit à l'agent au message suivant. Un sous-agent et l'agent jetable
d'un flux n'en reçoivent rien : ils répondent à un agent. Les textes sont dans
`crates/binome-core/src/apprentissage.rs`.

## 2. Essaie d'abord et calibration : la carte Prédictions

L'agent pose sa question dans la carte (`question:<id>`) et finit son tour. L'humain
écrit sa proposition et sa confiance de 0 à 100, ou choisit « Passer, donne ta
réponse » ; la carte l'envoie à l'agent, qui répond dans `reponse:<id>`. Puis
l'humain juge : oui, en partie, non. Il peut aussi noter une prédiction à lui, sans
agent.

La calibration compare la confiance annoncée à ce qui s'est vérifié :

- le **score de Brier** : la moyenne de (confiance - résultat)², sur 100 ; 0 est
  parfait, 25 revient à répondre au hasard ;
- par tranche de 20 points, l'annoncé et le vérifié ;
- le score sur les dix dernières, au fil du temps ;
- une phrase (« Trop sûr », « Trop prudent », « Bien placée ») à partir de cinq
  prédictions jugées et de plus de dix points d'écart.

## 3. Quiz et révisions

La carte demande à un agent des questions sur le code récent ou sur une notion.
Une question à choix se corrige seule ; sinon l'humain répond de tête et se juge.
L'agent écrit `question:<id>`, la carte `revision:<id>`.

**Les dates** suivent les boîtes de Leitner : 1, 3, 7, 16 et 35 jours au départ
(réglage de la carte). Une bonne réponse passe à la boîte suivante, une erreur
ramène à la première ; une question neuve part de la première. Les jours sont
ceux du calendrier de l'humain. Le plus en retard passe d'abord.

Le flux **Quiz après un commit** en écrit trois sur chaque commit.

## 4. Débat, pré-mortem, rétrospective

- **Débat** (carte et flux). Deux agents neufs défendent chacun une position :
  arguments vérifiables, et ce qui leur donnerait tort. Avec les répliques, chacun
  répond à l'autre (quatre tours d'agent au lieu de deux). L'humain tranche et dit
  pourquoi ; la décision devient une note de la mémoire commune, que tous les agents
  retrouvent ([connaissances.md](connaissances.md)). Changer d'avis corrige la même note.
- **Pré-mortem** (flux). « La tâche a échoué : pourquoi ? » Trois causes propres au
  projet et le plus petit essai utile, dans une note, puis l'humain donne son feu vert
  ou non. On le tape dans le fil, ou un agent le lance avant une grosse tâche.
- **Rétrospective** (flux). L'agent de la séance ajoute à la note « Rétrospectives »
  ce qui marche, ce qui a coincé, ce qui est à réviser et par où reprendre. Pour
  l'avoir sans y penser : un minuteur à l'étape Départ.

La carte Débat lance le flux livré même si le projet ne l'a pas ; s'il l'a, le sien
passe devant ([flux.md](flux.md) § 8).

## 5. Badge de confiance

L'agent finit par :

```
Confiance : moyenne. Incertain : la valeur de C3. Sources : docs/alim.md:12 ; mesure de ce matin.
```

Le fil retire cette ligne du texte et montre un badge ; au clic, l'incertitude et les
sources, celles qui sont des fichiers s'ouvrant dans la carte Code
(`web/src/confiance.ts`). C'est l'avis de l'agent sur lui-même, pas une mesure. Une
ligne écrite autrement reste du texte.

## 6. Modèle de projet

« Apprentissage » coche l'option « Comprendre » (Prédictions, Quiz), les explications
pas à pas et « Essaie d'abord ». Le badge, le débat et les flux se cochent en plus
([modeles-de-projet.md](modeles-de-projet.md)).

## Limites

- La carte ne vérifie pas une réponse écrite de tête : l'humain se juge.
- Les dates viennent de l'horloge de l'appareil où la carte est ouverte.
- Un agent peut oublier la consigne « Essaie d'abord » ou la ligne de confiance.
- Aucun rappel ne prévient qu'une révision attend : la carte le montre quand on l'ouvre.

## Tests

Unitaires : `apprentissage` et `heritage` (Rust), `apprendre.test.ts` (dates, Brier),
`confiance.test.ts`. Intégration : `tests/chat/apprentissage.rs` (consigne, mémoire),
`tests/chat/flux/apprentissage.rs` (flux). Navigateur : `e2e/apprentissage.spec.ts`.

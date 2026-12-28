# Diagnostic du PC (chantier 19)

Réglages, rubrique « Diagnostic » : ce dont Binome se sert sur ce PC, l'état de
chaque point (marche, absent, problème), la cause et quoi faire. Rien n'est
installé ni réparé tout seul.

| Sujet | Ce qui est vérifié |
| --- | --- |
| Conteneurs | Podman et Docker répondent vraiment (`podman info`) : droit refusé, service arrêté, plage d'identifiants absente ; agents lancés sans conteneur |
| Harness | trouvés, connectés, ou le message de leur échec |
| Modèles | serveurs locaux qui répondent et leurs modèles ; modèle de la recherche par le sens |
| Processeur graphique | la carte, le pilote NVIDIA, le calcul AMD, le droit de s'en servir |
| Voix | ce que fait le micro ; la voix qui lit les messages ; téléchargements interrompus |
| Outils | Git, navigateur des agents, LibreOffice, outil de capture |
| Système | trousseau des secrets, place sur le disque (problème sous 5 Gio) |

« Absent » n'est pas une panne : Binome s'en passe (comme un Docker arrêté quand
Podman sert). « Relancer » refait la
détection des harness, puis tout le reste. « Copier le rapport » donne un texte
à coller dans une demande d'aide : le dossier personnel y devient `~` et les
secrets du coffre y sont masqués. Si le trousseau ne répond pas, les messages
des harness sont cachés, faute de savoir quoi y masquer.

Le journal technique du moteur est dessous : [entretien.md](entretien.md) § 3.

**API** : `GET /api/diagnostic` → `{ version, systeme, points: [{ groupe, nom,
etat, detail, cause?, faire? }] }`. Un programme interrogé a huit secondes pour
répondre. Un appareil distant sans le droit « réglages » n'y a pas accès. Les règles sont dans `crates/binome-server/src/diagnostic/regles.rs`,
sans rien lire du PC ; `mod.rs` regarde le PC.

**Limites** : sous macOS et Windows, la carte graphique n'est pas lue ; un
harness qui se connecte mais dont l'abonnement est épuisé se voit dans la carte
Équipe, pas ici.

## Tests

`cargo test -p binome-server --lib diagnostic`, `--test chat diagnostic`,
`web/src/diagnostic.test.ts`, `web/e2e/diagnostic.spec.ts`.

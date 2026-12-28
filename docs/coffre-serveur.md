# Le coffre d'un serveur

Sur un PC, les valeurs des secrets sont dans le trousseau du système
([securite.md](securite.md)). Un serveur sans écran n'en a pas : elles vont dans
un fichier chiffré, et sa clé est rangée ailleurs. Le reste ne change pas : noms
dans les réglages, valeurs masquées partout. Code :
`crates/binome-store/src/coffre_fichier.rs`.

## Le fichier

`/var/lib/binome/coffre/secrets.json`, en 0600 dans un dossier en 0700 :

```json
{ "format": 1, "nonce": "…", "contenu": "…" }
```

`contenu` réunit tous les secrets, **noms compris**, chiffrés et scellés d'un bloc
par XChaCha20-Poly1305 (crate `chacha20poly1305`), avec un nonce neuf de 192 bits à
chaque écriture. Un octet changé, une valeur retirée ou une autre clé : le coffre
refuse de s'ouvrir.

- **Écriture d'un seul coup.** Un fichier neuf est écrit, envoyé sur le disque, puis
  prend la place de l'ancien : une coupure laisse l'un ou l'autre, entier.
- **À plusieurs programmes.** `secrets.json.verrou` fait passer les écritures une à la
  fois ; chacune relit le coffre d'abord.
- **Jamais d'écrasement.** Si le coffre ne s'ouvre pas (clé d'un autre, fichier abîmé,
  version plus récente), rien n'y est écrit et l'erreur dit quoi faire.

## La clé

32 octets au hasard, en 64 caractères hexadécimaux. Deux façons de la donner :

| | Où | Droits |
| --- | --- | --- |
| `CleCoffre::du_service` | `$CREDENTIALS_DIRECTORY/coffre-cle`, le secret que systemd remet au service | réglés par systemd |
| `CleCoffre::lire` | un fichier au choix | 0600 ou 0400, sinon refus |

L'installation la crée et la donne à systemd ; ce qu'il faut sauvegarder, et ce que
coûte sa perte, est dans [installation-serveur.md](installation-serveur.md) § 5. Sans
systemd : `(umask 077; openssl rand -hex 32 > coffre.cle)`, hors du dossier du coffre.
La clé ne s'affiche dans aucune erreur.

## Le choisir

| Variable | |
| --- | --- |
| `BINOME_TROUSSEAU=fichier` | prend ce coffre au lieu du trousseau du bureau |
| `BINOME_COFFRE` | son chemin |
| `BINOME_COFFRE_CLE` | le fichier de la clé, sans systemd |

L'installation les pose. S'il manque la clé, ou si elle n'en est pas une, Binome ne
démarre pas et dit pourquoi. Il retire de son environnement le jeton, le chemin de la
clé et le dossier des secrets de systemd avant de lancer quoi que ce soit.

## Limites

- Protège une copie du disque ou une sauvegarde qui n'a pas la clé, pas un serveur
  déjà pris : root et le compte `binome` peuvent lire l'une et l'autre.
- Remettre un ancien coffre entier ne se remarque pas.
- Changer la clé demande de redonner les secrets.

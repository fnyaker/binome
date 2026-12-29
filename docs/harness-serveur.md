# Les harness sur un serveur sans écran

Installer un harness dans le compte du serveur, puis s'y connecter depuis un
téléphone : Réglages, « Agents et modèles », « Installer un harness ». Les recettes
sont dans `crates/binome-agents/src/installer.rs`, une par harness du catalogue ; les
routes dans `crates/binome-server/src/harness.rs` (§ 4).

Vérifié dans les docs officielles et essayé pour de vrai le 28 décembre 2026, sous
Ubuntu 24.04 (glibc 2.39, x64), Node 22.24, dans un compte neuf et sans droits.
Aucun compte n'a été connecté : l'essai s'arrête à l'adresse ou au code affiché.

**Gemini CLI ou Antigravity ?** Depuis le 18 juin 2026, Google ne sert plus Gemini CLI
aux comptes personnels (gratuit, AI Pro, AI Ultra) : il faut une clé d'API payante ou
une licence d'entreprise. Son remplaçant est Antigravity CLI (`agy`). Gemini CLI reste
au catalogue, en dernier, avec cet avertissement dans la liste et avant la connexion.

## 1. Installer

| Harness | Moyen | Version | Il faut | Disque | Essayé |
| --- | --- | --- | --- | --- | --- |
| Claude Code | npm `@anthropic-ai/claude-code` | celle de Binome (2.1.358) | Node 22 | 310 Mo | oui |
| Codex | npm `@openai/codex` | celle de Binome (0.180.0) | Node 20 | 420 Mo | oui |
| pi | npm `@earendil-works/pi-coding-agent` | 1.12.0 | Node 22.19 | 170 Mo | oui |
| opencode | npm `opencode-ai` | celle de Binome (1.19.6) | Node 18 | 410 Mo | oui |
| Qwen Code | npm `@qwen-code/qwen-code` | celle de Binome (0.32.0) | Node 22 | 320 Mo | oui |
| Gemini CLI | npm `@google/gemini-cli` | celle de Binome (0.74.1) | Node 20 | 120 Mo | oui |
| Antigravity | `https://antigravity.google/cli/install.sh` | la dernière (1.6.4) | bash, curl, tar | 360 Mo | oui |
| GitHub Copilot | npm `@github/copilot` | 1.0.129 | Node 22 | 250 Mo | oui |
| Kilo | npm `@kilocode/cli` | 7.11.3 | Node 18 | 730 Mo | oui |
| Grok Build | npm `@xai-official/grok` | 1.0.116 | Node 20 | 270 Mo | oui |
| Cursor | `https://cursor.com/install` | la dernière (2026.12.23) | bash, curl, tar | 510 Mo | oui |
| goose | `download_cli.sh` de `aaif-goose/goose` | 1.64.0 (`GOOSE_VERSION`) | bash, curl, tar, bzip2 | 200 Mo | oui |
| Kimi Code | `https://code.kimi.ai/kimi-code/install.sh` | 2.11.1 (`KIMI_VERSION`) | bash, curl, tar | 180 Mo | oui |
| Devin | `https://cli.devin.ai/install.sh` | la dernière (3000.18.13) | bash, curl, tar | 280 Mo | oui |

Chaque installation prend de 4 à 18 secondes sur une bonne connexion. Les treize
autres qu'Antigravity, ensemble : 6,2 Go, dont 1,4 Go de cache npm (`~/.npm`, qui peut s'effacer).

- **Sans root.** npm installe avec `--prefix ~/.npm-global` ; les installeurs
  déposent dans `~/.local/bin`. `detect.rs` cherche déjà dans les deux.
- **Version.** `Recette::version` prend le choix de l'humain, sinon celle de
  `versions.rs`, sinon celle d'`EPINGLEES` (`installer.rs`). Cursor, Devin et
  Antigravity donnent toujours leur dernière version : leur installeur n'en accepte
  pas d'autre.
- **Node.** Le minimum tient compte de l'adaptateur ACP : `claude-agent-acp`
  demande Node 22, alors que Claude Code se contente de 18. Binome n'installe pas
  Node lui-même.
- **npm 12** ne lance plus les scripts d'installation d'un paquet. Sans
  `--allow-scripts=<paquet>`, Claude Code s'installe mais répond « native binary
  not installed » : la recette passe cette option, pour le seul paquet demandé.
  Essayé avec npm 10.9 et 12.2.
- **Kimi** irait dans `~/.kimi-code/bin`, où Binome ne cherche pas :
  `KIMI_INSTALL_DIR` le ramène dans `~/.local/bin`. L'installeur de `kimi.ai` est
  celui du monde entier, `kimi.com` celui de Chine.
- **Grok** : la doc donne aujourd'hui un installeur « unifié ». Il pose aussi
  `agent` (le nom que prend Cursor) et `cursor-agent` s'il est libre : Binome
  croirait Cursor installé. Le paquet npm de xAI ne pose que `grok` et `gork`.
- **Devin** finit par ouvrir sa connexion, impossible sans terminal, et sort en
  erreur alors que tout est en place : la recette se fie à sa ligne « Installed
  devin v… », puis vérifie la commande.

- **Antigravity** : son installeur ajoute `~/.local/bin` au `PATH` dans les
  `~/.bashrc` et `~/.profile` qui existent, même s'il y est déjà ; il refuse
  l'option `--skip-path` que donne la doc. S'il est déjà là, il ne fait rien :
  `agy` se met à jour tout seul (`AGY_CLI_DISABLE_AUTO_UPDATE=true` l'en empêche).
  Il demande la glibc : pas d'Alpine.

### Comment cela se passe

1. Node (ou les outils de l'installeur) est vérifié d'abord.
2. Un installeur est téléchargé en HTTPS seulement, redirections comprises, dans un
   dossier privé (0700) effacé à la fin ; s'il ne commence pas par `#!`, il n'est
   pas lancé. Il n'y a pas de somme à vérifier : aucun éditeur n'en publie pour son
   script. Cursor, Kimi, Devin et Antigravity vérifient ensuite eux-mêmes le programme qu'ils
   téléchargent ; goose, non.
3. L'installeur ne reçoit que `HOME`, `PATH`, la langue, le proxy et les
   certificats : aucune variable `BINOME_*`, aucune clé d'API.
4. Chaque ligne part vers l'écran, sans couleurs, une barre de progression dans son
   dernier état.
5. À la fin, à l'annulation ou après 15 minutes, tout ce qui a été lancé est
   arrêté, même un processus passé dans un autre groupe : il se reconnaît à la
   variable `BINOME_INSTALLATION`.
6. La commande doit répondre à `--version`, là où elle devait arriver. Si une autre
   copie passe avant elle dans le `PATH`, `masquee_par` le dit.

Les installations se font l'une après l'autre, dans l'ordre demandé : deux `npm
install -g` au même endroit se gênent. Fermer la page n'arrête rien. Installé, un
harness est cherché seul, connecté en ACP s'il est coché, et sa fiche apparaît.
Recommencer met à la version voulue.

## 2. Se connecter

La commande s'ouvre dans un terminal, dans la fiche du harness : c'est son parcours
normal. La page tire de l'écran l'adresse à ouvrir et le code à recopier ; Binome
n'enregistre et ne journalise rien de ce qui s'y tape ou s'y affiche.

| Harness | Commande | Ce qu'on voit | Vu jusqu'à |
| --- | --- | --- | --- |
| Claude Code | `claude auth login` (`--console` : facturé à l'usage) | une adresse ; la page donne un code à coller | l'adresse |
| Codex | `codex login --device-auth` | une adresse et un code à taper sur la page (15 min) | le code |
| pi | `pi auth login openai-codex --no-browser`, `pi auth login github-copilot --no-browser`, ou `pi` puis `/login` | une adresse et un code à taper sur la page | le code (ChatGPT) ; la question du domaine (Copilot) |
| opencode | `opencode auth login --provider openai --method "ChatGPT Pro/Plus (headless)"`, ou `opencode auth login` | une adresse et un code à taper sur la page ; sinon un menu | le code |
| Qwen Code | `qwen`, « Qwen Account with Subscription » | une adresse à ouvrir, rien à recopier | l'adresse |
| Antigravity | `SSH_CONNECTION=binome agy login --no-browser` | une adresse ; la page donne un code à coller | l'adresse, et le refus d'un faux code |
| Gemini CLI | `NO_BROWSER=true gemini`, « Use Gemini API Key » (« Sign in with Google » : licence d'entreprise) | un menu, puis la clé à coller | l'adresse de « Sign in with Google » |
| GitHub Copilot | `copilot login --device-code` | une adresse et un code à taper sur la page | pas essayé : l'hôte est filtré sur la machine d'essai |
| Cursor | `NO_OPEN_BROWSER=1 cursor-agent login` | une adresse à ouvrir (ou `q` pour un QR), rien à recopier | l'adresse |
| goose | `goose configure`, « Manual Configuration » | un menu, puis la clé d'API du fournisseur | le menu des fournisseurs |
| Kimi Code | `kimi login --region global` | une adresse et un code (30 min) | le code |
| Kilo | `kilo account login` | une adresse et un code | le code |
| Devin | `devin auth login --force-manual-token-flow` | une adresse ; la page donne un code à coller | l'adresse |
| Grok Build | `grok login --device-auth` | une adresse et un code à confirmer | le code |

**Retour sur localhost.** Le parcours habituel de Codex (port 1455), pi, opencode,
Copilot, Devin et Grok renvoie le navigateur sur `localhost`, donc sur la machine
où il tourne : les commandes ci-dessus l'évitent. goose y revient pour OpenRouter
(port 3000) : prendre la clé d'API. Le contournement officiel de Codex est
`ssh -L 1455:localhost:1455 serveur` ; il vaut pour les autres avec leur port.

**À savoir**

- Codex : autoriser d'abord la connexion par code dans les réglages de sécurité de
  ChatGPT, ou par l'administrateur de l'espace de travail.
- Copilot : sans trousseau de bureau, il demande s'il peut garder le jeton en clair
  dans `~/.copilot/` ; sans un oui, la connexion n'est pas gardée.
- Antigravity : `SSH_CONNECTION` lui fait ranger le compte dans un fichier plutôt que
  dans le trousseau, qu'un conteneur ne voit pas ([conteneurs.md](conteneurs.md)).
  Une clé d'API demande en plus `"modelProvider": "gemini"` dans
  `~/.gemini/antigravity-cli/settings.json`.
- pi : laisser vide le domaine GitHub Enterprise pour github.com.
- Kilo : l'adresse affichée est sur `uts.kiloapps.io`. `kilo account login` n'est
  pas dans la doc en ligne ; c'est la commande elle-même qui y renvoie quand on
  essaie `kilo auth login --provider kilo`.

### Avec un abonnement

| | |
| --- | --- |
| Oui | Codex (ChatGPT), Antigravity, Qwen, Copilot, Cursor, Kimi, Kilo, Devin, Grok |
| Oui, à soi seul | Claude Code : chacun se connecte lui-même au vrai Claude Code. Mais Anthropic demande une clé d'API aux produits bâtis sur l'Agent SDK, ce qu'emploie l'adaptateur ACP : à trancher avant d'ouvrir Binome à d'autres |
| Non | Gemini CLI : plus aucun compte personnel depuis le 18 juin 2026 |
| Selon le fournisseur | pi, opencode, goose |

Les conditions d'Antigravity le disent en toutes lettres : lancer `agy` non modifié
derrière l'interface d'un autre, par ACP, est permis ; prendre ses jetons pour les
employer hors de lui, s'en servir de simple relais vers un modèle, ou partager un
compte entre plusieurs personnes ne l'est pas.

pi propose aussi « Anthropic » avec un compte : aucune voie n'y mène ici, sa doc ne
le compte pas parmi les abonnements pris en charge.

### En solution de rechange : une variable

`Recette::variables` : `CLAUDE_CODE_OAUTH_TOKEN` (un an, donné par
`claude setup-token`) ou `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`,
`COPILOT_GITHUB_TOKEN`, `CURSOR_API_KEY`, `XAI_API_KEY`, `WINDSURF_API_KEY`
(Devin en ACP), `OPENAI_API_KEY`… Codex la prend plutôt sur l'entrée standard :
`codex login --with-api-key`. Une variable est un secret du serveur : elle va dans
le coffre, et `ANTHROPIC_API_KEY` passe avant l'abonnement.

## 3. Savoir si l'on est connecté

`Installateur::etat` répond « connecté », « non connecté » ou « inconnu », sans
consommer de requête à un modèle, sans lire de secret ni noter ce que dit la
commande.

| Harness | D'après |
| --- | --- |
| Claude Code, Codex, Kilo, Antigravity | le code de sortie de `claude auth status`, `codex login status`, `kilo account status`, `agy login --status` |
| Cursor | `cursor-agent status --format json`, `isAuthenticated` |
| Devin, Kimi | l'absence de « Not logged in », « No providers configured » dans `devin auth status`, `kimi provider list` |
| pi, opencode, Grok, Gemini | un fichier de comptes présent et non vide, jamais ouvert (`~/.pi/agent/auth.json`, `~/.local/share/opencode/auth.json`, `~/.grok/auth.json`, `~/.gemini/oauth_creds.json` ou `gemini-credentials.json`) |
| goose | la ligne `active_provider:` de `config.yaml`, qui ne contient pas de secret |
| Qwen Code, Copilot | « inconnu » : rien d'officiel. Ouvrir une session ACP le dit : `session/new` répond l'erreur -32000, « Authentication required » (essayé sur les deux) |

## 4. API

Jeton de l'interface exigé. Lire est permis à tout appareil ; le reste, à ceux du
propriétaire (`acces/mod.rs`).

| Route | Effet |
| --- | --- |
| `GET /api/harnesses/catalogue` | `{ refus, harness: [...] }` : ce qui s'installe, où en est chaque installation, le compte, les voies de connexion. `refus` : pourquoi cet appareil ne peut rien lancer (alors, aucune sortie d'installeur) |
| `POST /api/harnesses/{id}/installation` | met dans la file ; 409 si elle y est déjà |
| `DELETE` même adresse | annule, et arrête tout ce qu'elle avait lancé |
| `POST /api/harnesses/{id}/connexion`, `{ voie, cols, rows }` | ouvre le terminal de connexion ; 409 s'il est ouvert |
| `DELETE` même adresse | le ferme et l'oublie |
| `GET /ws/harnesses/{id}/connexion` | le relais des cartes Terminal ([terminal.md](terminal.md) § 4) |

- **Suivre.** La page relit le catalogue chaque seconde tant qu'une installation ou une
  connexion est en cours, et s'arrête ensuite. Lire ne lance rien : l'état d'un compte
  est gardé, et se relit après une installation, une connexion ou une détection.
- **Sortie d'un installeur.** Les 200 dernières lignes, en mémoire seulement, secrets
  du coffre masqués et dossier personnel écrit `~`.
- **Terminal de connexion.** Un par harness, dans le dossier personnel, sans variable
  `BINOME_*`. Son passé sert à le retrouver page rechargée : il s'efface dès que le
  compte est connecté, sinon dix minutes après la fin.
- **Fin.** Binome qui se ferme ou l'arrêt d'urgence de toute l'application arrêtent
  installations et connexions ; celui d'un projet n'y touche pas. Un appareil révoqué
  perd le terminal aussitôt.
- **Journal du serveur** : seulement qu'une installation a fini, et de quel harness.

Module : `Installateur::du_compte(&agents)` cherche aux mêmes endroits que la
détection ; `installer`, `connexion`, `etat`, `etat_sans_lancer`. `textes` porte tout ce
que lit l'humain, par variante ou identifiant, à traduire ; chaque erreur a son remède.
Interface : `web/src/harness.ts`, `HarnessInstaller.tsx`, `HarnessConnexion.tsx`.

## 5. Limites

- L'état « connecté » n'a été vu pour aucun harness, faute de compte : seul « non
  connecté » est vérifié. Les fichiers et textes attendus viennent des docs.
- Un fichier de comptes présent peut contenir une connexion finie ; seul un message
  à l'agent le dira. Une clé donnée par une variable n'est pas vue pour pi, opencode,
  Grok, Gemini et goose.
- Gemini CLI : un compte personnel connecté avant le 18 juin 2026 a laissé son
  fichier, et se voit donc encore « connecté ».
- `agy login --status` interroge Google quand le jeton d'une heure est fini : sans
  réseau, il répond « non connecté ».
- Un processus qui efface son environnement **et** change de groupe échappe à
  l'arrêt. Linux seulement (`/proc`).
- Le `PATH` du service de Binome doit contenir `node` : les commandes de Codex, pi,
  Qwen, Gemini et Copilot sont des scripts Node.
- Cursor : ses pages de doc sur la connexion renvoient aujourd'hui vers celles de
  Grok Build ; la commande vient de son aide et de l'essai.
- Pas essayé : ARM64, musl (Alpine), un Node trop vieux pour de vrai.

## 6. Sources

Lues le 28 décembre 2026, avec les scripts d'installation et le registre npm.

- Claude Code : [installation](https://code.claude.com/docs/en/setup), [connexion](https://code.claude.com/docs/en/authentication), [npm 12](https://code.claude.com/docs/en/troubleshoot-install), [conditions](https://code.claude.com/docs/en/legal-and-compliance)
- Codex : [connexion](https://learn.chatgpt.com/docs/auth)
- pi : [fournisseurs](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/providers.md), [abonnements](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/subscriptions.md)
- opencode : [introduction](https://opencode.ai/docs), [fournisseurs](https://opencode.ai/docs/providers)
- Qwen Code : [connexion](https://qwenlm.github.io/qwen-code-docs/en/users/configuration/auth/)
- Antigravity : [installation](https://antigravity.google/docs/getting-started), [connexion](https://antigravity.google/docs/cli/install/), [ACP](https://antigravity.google/docs/cli/acp/), [dépannage](https://antigravity.google/docs/cli/troubleshooting/), [conditions](https://antigravity.google/terms), [questions](https://antigravity.google/docs/faq/), [journal](https://github.com/google-antigravity/antigravity-cli/blob/main/CHANGELOG.md), [registre ACP](https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json), [jetons de Google](https://developers.google.com/identity/protocols/oauth2/native-app)
- Gemini CLI : [arrêt pour les particuliers](https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/), [connexion](https://github.com/google-gemini/gemini-cli/blob/main/docs/get-started/authentication.mdx), [questions](https://github.com/google-gemini/gemini-cli/blob/main/docs/resources/faq.md), [conditions](https://github.com/google-gemini/gemini-cli/blob/main/docs/resources/tos-privacy.md)
- Copilot : [connexion](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/authenticate-copilot-cli)
- goose : [installation](https://github.com/aaif-goose/goose/blob/main/documentation/docs/getting-started/installation.md), [fournisseurs](https://github.com/aaif-goose/goose/blob/main/documentation/docs/getting-started/providers.md), [réglages](https://github.com/aaif-goose/goose/blob/main/documentation/docs/guides/config-files.md)
- Kimi Code : [démarrer](https://github.com/MoonshotAI/kimi-code/blob/main/docs/en/guides/getting-started.md), [commandes](https://github.com/MoonshotAI/kimi-code/blob/main/docs/en/reference/kimi-command.md)
- Kilo : [CLI](https://kilo.ai/docs/code-with-ai/platforms/cli)
- Devin : [démarrer](https://docs.devin.ai/cli/index), [commandes](https://docs.devin.ai/cli/reference/commands), [dépannage](https://docs.devin.ai/cli/troubleshooting)
- Grok Build : [démarrer](https://docs.x.ai/build/overview), [connexion](https://docs.grok.com/build/enterprise#authentication)
- Cursor : [installeur](https://cursor.com/install), `cursor-agent login --help`

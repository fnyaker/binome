# Faire communiquer des cartes

Prends le premier qui convient ; n'écris pas ton propre protocole (minuteur qui relit, état d'une autre carte, message maison).

1. Un modèle le fait déjà (lister_modeles) : règle ses paramètres de sujet, sans code.
2. Une valeur que plusieurs cartes montrent ou changent (curseur, filtre, sélection) : binome.canal.
   const c = binome.canal("projet/seuil");
   c.surChangement((d) => { champ.value = d.valeur; });          // la valeur du moment d'abord, puis celles des autres cartes
   champ.oninput = () => c.ecrire({ valeur: Number(champ.value) }); // à chaque mouvement : seules les dernières valeurs partent
   c.lire() rend la dernière valeur vue ou écrite. Ta propre écriture ne te revient pas : pas de boucle.
3. Quelque chose qui arrive (un flux de mesures, un clic, une fin de calcul) : binome.emettre(sujet, donnees) et binome.ecouter(sujet, (donnees, evenement) => …). La dernière valeur arrive dès l'abonnement ; binome.historique(sujet, 200) rend les événements récents, le plus ancien d'abord.
4. Demander quelque chose à une autre carte et attendre sa réponse : binome.appeler et binome.repondre.
   binome.repondre("projet/calcul", async (d) => ({ valeur: d.a + d.b }));   // carte qui sait
   const r = await binome.appeler("projet/calcul", { a: 1, b: 2 });          // carte qui demande (10 s au plus)
   La carte qui répond doit être ouverte. Ouverte deux fois, elle peut recevoir la question deux fois : la première réponse compte.
5. Faire faire plusieurs étapes (agent, script, accord de l'humain) : un flux de travail, pas du code dans la carte.
   const r = await binome.flux.lancer("relecture", { texte });   // le résultat, une fois fini ; un refus ou un échec rejette
   La carte nomme ses flux dans son manifeste : "flux": ["relecture"]. Un flux publie sur les mêmes sujets, avec les mêmes types, et un sujet peut le lancer (lister_flux, creer_flux).
6. Un gros contenu (tableur, PDF, image, son, plus de quelques Kio) : dépose-le, et fais passer sa référence, de type document.
   const ref = await binome.documents.deposer(contenu, { nom: "mesures.csv", type: "text/csv" });   // un texte, un ArrayBuffer ou un Blob
   binome.emettre("projet/releve", ref);                                    // { document, nom, type, taille }
   const octets = await binome.documents.lire(ref);                         // un ArrayBuffer, dans la carte qui reçoit
   image.src = await binome.documents.url(ref);                             // une adresse pour <img>, <audio> ou <video>
   Le back-end d'une carte a les mêmes : binome.documents.deposer et lire, et deposer_fichier et lire_dans (JavaScript : deposerFichier, lireDans) sans charger le contenu en mémoire.
   Un document que plus rien ne cite (état d'une carte, dernière valeur d'un sujet, message) s'efface après un jour : garde sa référence dans binome.etat. Toi, tu le lis avec lire_document et tu en déposes un avec deposer_document.
7. Des octets en continu (son, image, mesures rapides), trop gros ou trop fréquents pour un événement : un tunnel.
   const t = binome.tunnel("projet/son");
   t.surMessage = (octets) => { … };                 // un Uint8Array par message, 16 Mio au plus
   t.surOuverture = () => { t.envoyer(octets); };    // quelqu'un est en face ; surFermeture : plus personne
   Dans le manifeste, "tunnels": { "projet/son": "direct" }. direct : un lecteur en retard ne reçoit que le dernier message ; complet : rien ne se perd, et await t.envoyer(…) suit son rythme. Un nom en projet/ ou canevas/ relie les cartes qui le déclarent ; un autre, la carte à son back-end. Rien n'est gardé : une carte ouverte après coup ne reçoit que la suite.
8. L'état d'une seule carte (partagé entre onglets, gardé dans le projet) : binome.etat, pas le bus.

Déclare chaque sujet avec son type, des deux côtés :
   "publie": { "projet/seuil": "valeur" }, "ecoute": { "projet/seuil": "valeur" }
Une carte qui lit et écrit un canal le déclare dans les deux ; celle qui appelle, dans publie ; celle qui répond, dans ecoute.

Sujets : projet/<nom> atteint les cartes de tous les canevas ; tout autre nom, celles du canevas de la carte. Un nom court, en minuscules, sans accent ni espace. Deux sujets communs, déjà compris par les modèles :
- projet/selection (type selection) : l'élément choisi, montré par toutes les cartes qui le connaissent ;
- projet/fichier (type fichier) : le fichier à ouvrir.

Essaie l'échange pour de vrai : essayer_carte ouvre une carte avec d'autres (avec), fait tes gestes et rend l'image et les événements. Une carte qui se sert elle-même de la molette (zoom) appelle preventDefault, sinon elle fait défiler le canevas.

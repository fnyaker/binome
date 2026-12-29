# Making cards talk to each other

Take the first one that fits; do not write your own protocol (a timer that re-reads, the state of another card, a homemade message).

1. A template already does it (lister_modeles): set its topic parameters, without code.
2. A value that several cards show or change (slider, filter, selection): binome.canal.
   const c = binome.canal("projet/seuil");
   c.surChangement((d) => { champ.value = d.valeur; });          // the current value first, then those of the other cards
   champ.oninput = () => c.ecrire({ valeur: Number(champ.value) }); // on every move: only the latest values are sent
   c.lire() returns the last value seen or written. Your own write does not come back to you: no loop.
3. Something that happens (a stream of measurements, a click, the end of a computation): binome.emettre(sujet, donnees) and binome.ecouter(sujet, (donnees, evenement) => …). The last value arrives as soon as you subscribe; binome.historique(sujet, 200) returns recent events, oldest first.
4. Asking another card for something and waiting for its answer: binome.appeler and binome.repondre.
   binome.repondre("projet/calcul", async (d) => ({ valeur: d.a + d.b }));   // the card that knows
   const r = await binome.appeler("projet/calcul", { a: 1, b: 2 });          // the card that asks (10 s at most)
   The card that answers must be open. Open twice, it may receive the question twice: the first answer counts.
5. Having several steps done (agent, script, human approval): a workflow, not code in the card.
   const r = await binome.flux.lancer("relecture", { texte });   // the result, once finished; a refusal or a failure rejects
   The card names its flows in its manifest: "flux": ["relecture"]. A flow publishes on the same topics, with the same types, and a topic can start it (lister_flux, creer_flux).
6. Large content (spreadsheet, PDF, image, sound, more than a few KiB): upload it, and pass its reference, of type document.
   const ref = await binome.documents.deposer(contenu, { nom: "mesures.csv", type: "text/csv" });   // a text, an ArrayBuffer or a Blob
   binome.emettre("projet/releve", ref);                                    // { document, nom, type, taille }
   const octets = await binome.documents.lire(ref);                         // an ArrayBuffer, in the card that receives it
   image.src = await binome.documents.url(ref);                             // an address for <img>, <audio> or <video>
   A card's back end has the same ones: binome.documents.deposer and lire, and deposer_fichier and lire_dans (JavaScript: deposerFichier, lireDans) without loading the content in memory.
   A document that nothing cites anymore (state of a card, last value of a topic, message) is deleted after a day: keep its reference in binome.etat. You read it with lire_document and upload one with deposer_document.
7. Continuous bytes (sound, image, fast measurements), too large or too frequent for an event: a tunnel.
   const t = binome.tunnel("projet/son");
   t.surMessage = (octets) => { … };                 // one Uint8Array per message, 16 MiB at most
   t.surOuverture = () => { t.envoyer(octets); };    // someone is on the other side; surFermeture: nobody anymore
   In the manifest, "tunnels": { "projet/son": "direct" }. direct: a late reader only gets the latest message; complet: nothing is lost, and await t.envoyer(…) follows its pace. A name in projet/ or canevas/ links the cards that declare it; any other, the card to its back end. Nothing is kept: a card opened later only receives what follows.
8. The state of a single card (shared between tabs, kept in the project): binome.etat, not the bus.

Declare each topic with its type, on both sides:
   "publie": { "projet/seuil": "valeur" }, "ecoute": { "projet/seuil": "valeur" }
A card that reads and writes a channel declares it in both; one that calls, in publie; one that answers, in ecoute.

Topics: projet/<name> reaches the cards of every canvas; any other name, those on the card's own canvas. A short name, in lowercase, without accents or spaces. Two shared topics, which the templates already understand:
- projet/selection (type selection): the selected item, shown by every card that knows it;
- projet/fichier (type fichier): the file to open.

Try the exchange for real: essayer_carte opens a card with others (avec), makes your gestures and returns the picture and the events. A card that uses the wheel itself (zoom) calls preventDefault, otherwise it scrolls the canvas.

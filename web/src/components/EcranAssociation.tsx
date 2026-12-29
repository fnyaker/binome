import { Show, createSignal, onMount } from "solid-js";

import { SANS_NOM, localActor } from "../api";
import { associer, grouper, nomAppareil } from "../acces";
import { fragments, tr } from "../langues/langue";

/** Le premier écran d'un appareil inconnu : il échange un code, montré par la
 * machine où tourne Binome ou par un appareil du propriétaire, contre son
 * propre jeton (docs/acces-distant.md). */
export default function EcranAssociation(props: { code: string | null; retire: boolean; onAssocie: () => void }) {
  const [code, setCode] = createSignal(props.code ? grouper(props.code) : "");
  const [nom, setNom] = createSignal(nomAppareil(navigator.userAgent));
  const connu = localActor().name;
  const [personne, setPersonne] = createSignal(connu === SANS_NOM ? "" : connu);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  let champ!: HTMLInputElement;
  onMount(() => {
    if (!props.code) champ.focus();
  });
  const valider = async (e: Event) => {
    e.preventDefault();
    setErreur(null);
    setOccupe(true);
    try {
      await associer(code(), nom(), personne());
      props.onAssocie();
    } catch (x) {
      setErreur(x instanceof Error ? x.message : String(x));
      setOccupe(false);
    }
  };
  return (
    <main class="association">
      <form onSubmit={valider}>
        <h1>{tr("Associer cet appareil")}</h1>
        <Show when={props.retire}>
          <p role="status">{tr("Cet appareil n'est plus associé à Binome.")}</p>
        </Show>
        <p class="muted">
          {fragments(
            tr("Il faut un code. Dans Binome, sur la machine où il tourne ou sur un appareil à toi déjà associé : Réglages, « Appareils », « Associer un appareil ». Sur un serveur : <code>sudo binome serveur --associer</code>."),
          ).map((f) => (f.balise ? <span class="mono">{f.texte}</span> : f.texte))}
        </p>
        <label>
          {tr("Code")}
          <input
            ref={champ}
            class="mono"
            required
            autocomplete="one-time-code"
            autocapitalize="characters"
            spellcheck={false}
            value={code()}
            onInput={(e) => setCode(e.currentTarget.value)}
          />
        </label>
        <label>
          {tr("Ton nom")}
          <input
            required
            maxLength={60}
            autocomplete="given-name"
            placeholder={tr("Celui que les autres verront")}
            value={personne()}
            onInput={(e) => setPersonne(e.currentTarget.value)}
          />
        </label>
        <label>
          {tr("Nom de cet appareil")}
          <input required maxLength={60} value={nom()} onInput={(e) => setNom(e.currentTarget.value)} />
        </label>
        <Show when={erreur()}>
          <p class="error" role="alert">
            {erreur()}
          </p>
        </Show>
        <button type="submit" class="primary" disabled={occupe()}>{tr("Associer")}</button>
      </form>
    </main>
  );
}

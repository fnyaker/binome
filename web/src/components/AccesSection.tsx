import { For, Show, createResource, createSignal, onCleanup } from "solid-js";

import { etapes, grouper, nomPropose, vuIlYA } from "../acces";
import { type AccesDistant, type AppareilAssocie, type CodeAcces, type EtatAcces, api } from "../api";
import { errorText } from "../dossiers";

const MODES: { valeur: AccesDistant["mode"]; libelle: string }[] = [
  { valeur: "tailscale", libelle: "Par Tailscale (conseillé)" },
  { valeur: "certificat", libelle: "Réseau local, avec un certificat à installer" },
];

/** Rubrique « Accès depuis un téléphone » : l'ouvrir, associer un appareil,
 * le retirer (docs/acces-distant.md). Elle n'existe que sur le PC. */
export default function AccesSection() {
  const [etat, { mutate }] = createResource(() => api.acces());
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const [code, setCode] = createSignal<CodeAcces | null>(null);
  const [mode, setMode] = createSignal<AccesDistant["mode"] | null>(null);
  const [nom, setNom] = createSignal<string | null>(null);
  const [apercus, setApercus] = createSignal<number | null>(null);
  let suivi: ReturnType<typeof setInterval> | undefined;
  const fermerCode = () => {
    clearInterval(suivi);
    setCode(null);
  };
  onCleanup(() => clearInterval(suivi));

  const agir = async (f: () => Promise<EtatAcces | void>) => {
    setErreur(null);
    setOccupe(true);
    try {
      const e = await f();
      if (e) mutate(e);
    } catch (e) {
      setErreur(errorText(e));
    } finally {
      setOccupe(false);
    }
  };
  const voulu = (e: EtatAcces, actif: boolean): AccesDistant => {
    const m = mode() ?? e.reglages.mode;
    return { actif, mode: m, nom: nom() ?? nomPropose(e, m), apercus: apercus() ?? e.reglages.apercus };
  };
  const regler = (e: EtatAcces, actif: boolean) => {
    fermerCode();
    return agir(() => api.reglerAcces(voulu(e, actif)));
  };
  const demanderCode = () =>
    agir(async () => {
      fermerCode();
      const c = await api.codeAcces();
      const avant = etat()?.appareils.length;
      const fin = Date.now() + c.secondes * 1000;
      setCode(c);
      // Le code disparaît dès que l'appareil est associé, ou qu'il est périmé.
      suivi = setInterval(async () => {
        const e = await api.acces().catch(() => undefined);
        if (e) mutate(e);
        if (Date.now() > fin || (e && e.appareils.length !== avant)) fermerCode();
      }, 2000);
    });

  const ligne = (a: AppareilAssocie) => (
    <tr data-appareil={a.nom}>
      <td>{a.nom}</td>
      <td class="muted small">{vuIlYA(a.vuLe)}</td>
      <td>
        <input
          type="checkbox"
          aria-label={`${a.nom} peut changer les réglages`}
          checked={a.reglages}
          disabled={occupe()}
          onChange={(e) => agir(() => api.permettreAppareil(a.id, e.currentTarget.checked))}
        />
      </td>
      <td class="row-actions">
        <button class="link small" disabled={occupe()} onClick={() => agir(() => api.retirerAppareil(a.id))}>
          Retirer
        </button>
      </td>
    </tr>
  );

  return (
    <section class="acces">
      <h3>Accès depuis un téléphone</h3>
      <p class="muted small">
        Fermé par défaut. Une fois ouvert, seuls les appareils que tu associes entrent, en HTTPS, et jamais depuis
        Internet.
      </p>
      <Show when={etat()} fallback={<p class="muted small">{etat.error ? errorText(etat.error) : "Lecture…"}</p>}>
        {(e) => {
          const m = () => mode() ?? e().reglages.mode;
          const ouvert = () => e().adresse !== null;
          return (
            <>
              <label class="field">
                Comment le téléphone joint ce PC
                <select
                  value={m()}
                  disabled={ouvert()}
                  onChange={(x) => {
                    setMode(x.currentTarget.value as AccesDistant["mode"]);
                    setNom(null);
                  }}
                >
                  <For each={MODES}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
                </select>
              </label>
              <Show when={m() === "tailscale" && etapes(e().tailscale)}>{(t) => <p class="muted small">{t()}</p>}</Show>
              <label class="field">
                {m() === "tailscale" ? "Nom de ce PC dans Tailscale" : "Adresse de ce PC sur le réseau"}
                <input
                  class="mono"
                  list="adresses-du-pc"
                  disabled={ouvert()}
                  value={nom() ?? nomPropose(e(), m())}
                  onInput={(x) => setNom(x.currentTarget.value)}
                />
              </label>
              <datalist id="adresses-du-pc">
                <For each={m() === "certificat" ? e().adresses : []}>{(a) => <option value={a} />}</For>
              </datalist>
              <label class="field">
                Aperçus d'applications à la fois (un port chacun)
                <input
                  type="number"
                  min="0"
                  max="8"
                  disabled={ouvert()}
                  value={apercus() ?? e().reglages.apercus}
                  onChange={(x) => setApercus(x.currentTarget.valueAsNumber || 0)}
                />
              </label>
              <Show when={e().adresse}>
                {(a) => (
                  <p role="status">
                    Ouvert à l'adresse <span class="mono">{a()}</span>
                  </p>
                )}
              </Show>
              <Show when={ouvert() && m() === "certificat"}>
                <p class="muted small">
                  Une seule fois par téléphone : ouvre <span class="mono">{e().adresse}/certificat-binome.crt</span> dessus
                  malgré l'avertissement, puis installe ce certificat dans ses réglages de sécurité. Il ne vaut que pour
                  des adresses de réseau privé.
                </p>
              </Show>
              <div class="inline-form">
                <Show
                  when={ouvert()}
                  fallback={
                    <button disabled={occupe()} onClick={() => regler(e(), true)}>
                      Ouvrir l'accès
                    </button>
                  }
                >
                  <button disabled={occupe()} onClick={demanderCode}>
                    Associer un appareil
                  </button>
                  <button disabled={occupe()} onClick={() => regler(e(), false)}>
                    Fermer l'accès
                  </button>
                </Show>
              </div>
              <Show when={erreur() ?? e().erreur}>
                {(t) => (
                  <p class="error small" role="alert">
                    {t()}
                  </p>
                )}
              </Show>
              <Show when={!ouvert() && m() === "tailscale" && erreur() && e().tailscale.commandes.length > 0}>
                <details>
                  <summary>Les commandes que Binome lance</summary>
                  <pre class="small">{e().tailscale.commandes.join("\n")}</pre>
                </details>
              </Show>
              <Show when={code()}>
                {(c) => (
                  <div class="acces-code">
                    <img alt="QR à lire avec l'appareil photo du téléphone" src={`data:image/svg+xml,${encodeURIComponent(c().qr)}`} />
                    <div>
                      <p>Lis ce QR avec le téléphone, ou ouvre l'adresse ci-dessus et tape ce code :</p>
                      <p class="mono acces-chiffres">{grouper(c().code)}</p>
                      <p class="muted small">Il sert une fois et vaut cinq minutes.</p>
                      <button onClick={fermerCode}>Terminé</button>
                    </div>
                  </div>
                )}
              </Show>
              <Show when={e().appareils.length > 0}>
                <table class="agents-table">
                  <thead>
                    <tr>
                      <th>Appareil</th>
                      <th>Dernière visite</th>
                      <th>Peut changer les réglages</th>
                      <th />
                    </tr>
                  </thead>
                  <tbody>
                    <For each={e().appareils}>{ligne}</For>
                  </tbody>
                </table>
              </Show>
            </>
          );
        }}
      </Show>
    </section>
  );
}

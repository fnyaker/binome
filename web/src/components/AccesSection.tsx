import { For, Show, createResource, createSignal, onCleanup } from "solid-js";

import { grouper, manque, nomPropose, nouveau, vuIlYA } from "../acces";
import { type AccesDistant, type AppareilAssocie, type CodeAcces, type EtatAcces, api } from "../api";
import { errorText } from "../dossiers";
import BoutonSur from "./BoutonSur";
import ChampNombre from "./ChampNombre";

const MODES: { valeur: AccesDistant["mode"]; libelle: string }[] = [
  { valeur: "tailscale", libelle: "Par Tailscale (conseillé)" },
  { valeur: "certificat", libelle: "Réseau local, avec un certificat à installer" },
];

/** Rubrique « Accès depuis un téléphone » : l'ouvrir, associer un appareil,
 * le retirer (docs/acces-distant.md). Elle n'existe que sur le PC. */
export default function AccesSection() {
  const [etat, { mutate, refetch }] = createResource(() => api.acces());
  const [fait, setFait] = createSignal<string | null>(null);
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
    setFait(null);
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
      const avant = etat()?.appareils ?? [];
      const fin = Date.now() + c.secondes * 1000;
      setCode(c);
      // Le code disparaît dès que l'appareil est associé, ou qu'il est périmé.
      suivi = setInterval(async () => {
        const e = await api.acces().catch(() => undefined);
        if (e) mutate(e);
        const venu = e && nouveau(avant, e.appareils);
        if (venu) setFait(`« ${venu.nom} » est associé.`);
        else if (Date.now() > fin) setFait("Le code n'est plus valable : demandes-en un autre.");
        else return;
        fermerCode();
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
        <BoutonSur
          libelle="Retirer"
          confirmer="Retirer pour de bon"
          nom={`Retirer ${a.nom}`}
          disabled={occupe()}
          onConfirme={() =>
            void agir(async () => {
              const e = await api.retirerAppareil(a.id);
              setFait(`« ${a.nom} » n'a plus accès à ce PC.`);
              return e;
            })
          }
        />
      </td>
    </tr>
  );

  return (
    <section class="acces">
      <h3>Accès depuis un téléphone</h3>
      <p class="muted small">
        Binome sur ton téléphone, ta tablette ou un autre PC. Seuls les appareils que tu associes ici entrent.
      </p>
      <Show
        when={etat.error ? undefined : etat()}
        fallback={<p class="muted small">{etat.error ? errorText(etat.error) : "Lecture…"}</p>}
      >
        {(e) => {
          const m = () => mode() ?? e().reglages.mode;
          const ouvert = () => e().adresse !== null;
          const absent = () => (m() === "tailscale" ? manque(e().tailscale) : null);
          const sansReseau = () => m() === "certificat" && e().adresses.length === 0;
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
              <Show when={!ouvert() && absent()}>
                {(quoi) => (
                  <div class="acces-etapes">
                    <p class="small">
                      Tailscale relie tes appareils entre eux, chez toi comme dehors. Il est gratuit pour un usage personnel.
                    </p>
                    <ol class="small">
                      <Show when={quoi() === "installer"}>
                        <li>
                          Installe-le sur ce PC et sur le téléphone :{" "}
                          <a href="https://tailscale.com/download" target="_blank" rel="noreferrer">
                            tailscale.com/download
                          </a>
                        </li>
                      </Show>
                      <li>
                        Connecte-le sur les deux, avec le même compte (sur ce PC :{" "}
                        <span class="mono">sudo tailscale up</span>)
                      </li>
                    </ol>
                    <button disabled={etat.loading} onClick={() => void refetch()}>
                      {etat.loading ? "Vérification…" : "C'est fait, vérifier"}
                    </button>
                  </div>
                )}
              </Show>
              <Show when={sansReseau()}>
                <p class="small">Ce PC n'est sur aucun réseau local : connecte-le au même Wi-Fi que le téléphone.</p>
              </Show>
              <Show when={ouvert() || !(absent() || sansReseau())}>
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
                  Aperçus d'applications à la fois
                  <ChampNombre
                    label="Aperçus d'applications à la fois"
                    min={0}
                    max={8}
                    disabled={ouvert()}
                    value={apercus() ?? e().reglages.apercus}
                    onChange={setApercus}
                  />
                </label>
              </Show>
              <Show when={e().adresse}>
                {(a) => (
                  <p role="status">
                    Ouvert à l'adresse <span class="mono">{a()}</span>
                  </p>
                )}
              </Show>
              <Show when={ouvert() && m() === "certificat"}>
                <p class="muted small">
                  Une fois par téléphone, avant de l'associer : ouvre-y{" "}
                  <span class="mono">{e().adresse}/certificat-binome.crt</span> malgré l'avertissement, puis installe ce
                  certificat dans ses réglages de sécurité.
                </p>
              </Show>
              <div class="inline-form">
                <Show
                  when={ouvert()}
                  fallback={
                    <button disabled={occupe() || absent() !== null || sansReseau()} onClick={() => regler(e(), true)}>
                      {occupe() ? "Ouverture…" : "Ouvrir l'accès"}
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
              <Show when={fait()}>
                <p class="small" role="status">
                  {fait()}
                </p>
              </Show>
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
                    <img
                      alt="QR à lire avec l'appareil photo du téléphone"
                      src={`data:image/svg+xml,${encodeURIComponent(c().qr)}`}
                    />
                    <div>
                      <p>Lis ce QR avec le téléphone, ou ouvre l'adresse ci-dessus et tape ce code :</p>
                      <p class="mono acces-chiffres">{grouper(c().code)}</p>
                      <p class="muted small">Il sert une fois et vaut cinq minutes.</p>
                      <button onClick={fermerCode}>Terminé</button>
                    </div>
                  </div>
                )}
              </Show>
              <Show
                when={e().appareils.length > 0}
                fallback={
                  <Show when={ouvert() && !code()}>
                    <p class="muted small">Aucun appareil associé : personne n'entre encore.</p>
                  </Show>
                }
              >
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

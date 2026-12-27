import { For, Show, createResource, createSignal, onCleanup } from "solid-js";

import { grouper, manque, nomPropose, nouveau, vuIlYA } from "../acces";
import { type AccesDistant, type AppareilAssocie, type CodeAcces, type EtatAcces, api } from "../api";
import { errorText } from "../dossiers";
import { Choix, Confirmer, Nombre } from "./Champs";
import Ligne, { Groupe } from "./Ligne";

const MODES: { valeur: AccesDistant["mode"]; libelle: string }[] = [
  { valeur: "tailscale", libelle: "Par Tailscale (conseillé)" },
  { valeur: "certificat", libelle: "Réseau local, avec un certificat" },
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
    <li data-appareil={a.nom}>
      <div class="element-texte">
        <span class="element-nom">{a.nom}</span>
        <span class="ligne-aide">
          {a.personne ? `${a.personne}, ` : ""}
          {vuIlYA(a.vuLe)}
        </span>
      </div>
      <label class="element-case">
        <input
          type="checkbox"
          aria-label={`${a.nom} peut changer les réglages`}
          checked={a.reglages}
          disabled={occupe()}
          onChange={(e) => agir(() => api.permettreAppareil(a.id, { reglages: e.currentTarget.checked }))}
        />
        Peut changer les réglages
      </label>
      <label class="element-case" title="Dans un conteneur, ou sur ce PC si tu l'as permis dans « Code et terminal »">
        <input
          type="checkbox"
          aria-label={`${a.nom} peut ouvrir un terminal`}
          checked={a.terminal}
          disabled={occupe()}
          onChange={(e) => agir(() => api.permettreAppareil(a.id, { terminal: e.currentTarget.checked }))}
        />
        Peut ouvrir un terminal
      </label>
      <Confirmer
        nom="Retirer"
        titre={`Retirer ${a.nom}`}
        confirme="Retirer pour de bon"
        disabled={occupe()}
        onOui={() =>
          void agir(async () => {
            const e = await api.retirerAppareil(a.id);
            setFait(`« ${a.nom} » n'a plus accès à ce PC.`);
            return e;
          })
        }
      />
    </li>
  );
  const lu = () => (etat.error ? undefined : etat.latest);

  return (
    <section class="acces">
      <Groupe titre="Accès depuis un téléphone" aide="Seuls les appareils que tu associes entrent, en HTTPS, jamais depuis Internet.">
        <Show when={lu()} fallback={<p class="liste-vide">{etat.error ? errorText(etat.error) : "Chargement…"}</p>}>
          {(e) => {
            const m = () => mode() ?? e().reglages.mode;
            const ouvert = () => e().adresse !== null;
            const absent = () => (!ouvert() && m() === "tailscale" ? manque(e().tailscale) : null);
            const sansReseau = () => !ouvert() && m() === "certificat" && e().adresses.length === 0;
            const pret = () => absent() === null && !sansReseau();
            return (
              <>
                <Ligne
                  nom="Comment le téléphone joint ce PC"
                  aide={m() === "tailscale" ? "Tailscale relie tes appareils entre eux, chez toi comme dehors. Gratuit pour un usage personnel." : undefined}
                >
                  {(l) => (
                    <Choix
                      {...l}
                      valeur={m()}
                      options={MODES}
                      disabled={ouvert()}
                      onChange={(v) => {
                        setMode(v as AccesDistant["mode"]);
                        setNom(null);
                      }}
                    />
                  )}
                </Ligne>
                <Show when={absent()}>
                  {(quoi) => (
                    <div class="acces-etapes">
                      <ol>
                        <Show when={quoi() === "installer"}>
                          <li>
                            Installe Tailscale sur ce PC et sur le téléphone :{" "}
                            <a href="https://tailscale.com/download" target="_blank" rel="noreferrer">
                              tailscale.com/download
                            </a>
                          </li>
                        </Show>
                        <li>
                          Connecte-le sur les deux, avec le même compte (sur ce PC : <span class="mono">sudo tailscale up</span>).
                        </li>
                      </ol>
                      <button class="petit" disabled={etat.loading} onClick={() => void refetch()}>
                        {etat.loading ? "Vérification…" : "C'est fait, vérifier"}
                      </button>
                    </div>
                  )}
                </Show>
                <Show when={sansReseau()}>
                  <p class="acces-note">Ce PC n'est sur aucun réseau local : connecte-le au même Wi-Fi que le téléphone.</p>
                </Show>
                <Show when={pret()}>
                <Ligne nom={m() === "tailscale" ? "Nom de ce PC dans Tailscale" : "Adresse de ce PC sur le réseau"}>
                  {(l) => (
                    <input
                      {...l}
                      class="mono"
                      list="adresses-du-pc"
                      disabled={ouvert()}
                      value={nom() ?? nomPropose(e(), m())}
                      onInput={(x) => setNom(x.currentTarget.value)}
                    />
                  )}
                </Ligne>
                <Ligne nom="Aperçus d'applications à la fois" aide="Chacun prend un port de ce PC.">
                  {(l) => (
                    <Nombre {...l} min={0} max={8} disabled={ouvert()} valeur={apercus() ?? e().reglages.apercus} onChange={setApercus} />
                  )}
                </Ligne>
                </Show>
                <Show when={ouvert() && m() === "certificat"}>
                  <p class="acces-note">
                    Une fois par téléphone, avant de l'associer : ouvre-y <span class="mono">{e().adresse}/certificat-binome.crt</span> malgré l'avertissement,
                    puis installe ce certificat dans ses réglages de sécurité.
                  </p>
                </Show>
                <Show when={!ouvert() && m() === "tailscale" && erreur() && e().tailscale.commandes.length > 0}>
                  <details class="acces-note">
                    <summary>Les commandes que Binome lance</summary>
                    <pre class="small">{e().tailscale.commandes.join("\n")}</pre>
                  </details>
                </Show>
                <datalist id="adresses-du-pc">
                  <For each={m() === "certificat" ? e().adresses : []}>{(a) => <option value={a} />}</For>
                </datalist>
                <div class="groupe-pied">
                  <Show when={e().adresse}>
                    {(a) => (
                      <p role="status">
                        Ouvert à l'adresse <span class="mono">{a()}</span>
                      </p>
                    )}
                  </Show>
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
                  <Show
                    when={ouvert()}
                    fallback={
                      <button class="primaire" disabled={occupe() || !pret()} onClick={() => regler(e(), true)}>
                        {occupe() ? "Ouverture…" : "Ouvrir l'accès"}
                      </button>
                    }
                  >
                    <button disabled={occupe()} onClick={() => regler(e(), false)}>
                      Fermer l'accès
                    </button>
                    <button class="primaire" disabled={occupe()} onClick={demanderCode}>
                      Associer un appareil
                    </button>
                  </Show>
                </div>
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
              </>
            );
          }}
        </Show>
      </Groupe>
      <Show
        when={(lu()?.appareils.length ?? 0) > 0}
        fallback={
          <Show when={lu()?.adresse && !code()}>
            <p class="acces-note">Aucun appareil associé : personne n'entre encore.</p>
          </Show>
        }
      >
        <Groupe nu titre="Appareils associés">
          <ul class="liste-reglages">
            <For each={lu()!.appareils}>{ligne}</For>
          </ul>
        </Groupe>
      </Show>
    </section>
  );
}

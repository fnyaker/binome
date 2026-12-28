import { For, Show, createResource, createSignal, onCleanup } from "solid-js";

import { grouper, manque, nomPropose, nouveau } from "../acces";
import { type AccesDistant, type AppareilAssocie, type CodeAcces, type EtatAcces, api } from "../api";
import { errorText } from "../dossiers";
import { moi, relireMoi } from "../moi";
import { Choix, Nombre } from "./Champs";
import LigneAppareil, { type Depart } from "./LigneAppareil";
import Ligne, { Groupe } from "./Ligne";
import { fragments, tr } from "../langues/langue";

const MODES: { valeur: AccesDistant["mode"]; libelle: string }[] = [
  { valeur: "tailscale", libelle: tr("Par Tailscale (conseillé)") },
  { valeur: "certificat", libelle: tr("Réseau local, avec un certificat") },
];

/** Une phrase dont l'adresse ou la commande (`<code>`) s'écrit en chasse fixe. */
const avecCode = (texte: string) => fragments(texte).map((f) => (f.balise ? <span class="mono">{f.texte}</span> : f.texte));

/** Rubrique « Accès depuis un téléphone » : l'ouvrir, associer un appareil,
 * le retirer (docs/acces-distant.md). Sur un appareil du propriétaire, elle
 * associe et retire, sans ouvrir ni fermer. */
export default function AccesSection() {
  const [etat, { mutate, refetch }] = createResource(() => api.acces());
  const [fait, setFait] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const [code, setCode] = createSignal<CodeAcces | null>(null);
  const [mode, setMode] = createSignal<AccesDistant["mode"] | null>(null);
  const [nom, setNom] = createSignal<string | null>(null);
  const [apercus, setApercus] = createSignal<number | null>(null);
  /** Le prochain appareil associé est au propriétaire. */
  const [aMoi, setAMoi] = createSignal(false);
  /** Ce que cet appareil s'apprête à se retirer. */
  const [depart, setDepart] = createSignal<Depart | null>(null);
  let suivi: ReturnType<typeof setInterval> | undefined;
  const fermerCode = () => {
    clearInterval(suivi);
    setCode(null);
  };
  /** Une case oubliée cochée donnerait tout à l'appareil suivant. */
  const finirCode = () => {
    fermerCode();
    setAMoi(false);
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
      const c = await api.codeAcces(aMoi());
      const avant = etat()?.appareils ?? [];
      const fin = Date.now() + c.secondes * 1000;
      setCode(c);
      // Le code disparaît dès que l'appareil est associé, ou qu'il est périmé.
      suivi = setInterval(async () => {
        const e = await api.acces().catch(() => undefined);
        if (e) mutate(e);
        const venu = e && nouveau(avant, e.appareils);
        if (venu) setFait(tr("« {nom} » est associé.", { nom: venu.nom }));
        else if (Date.now() > fin) setFait(tr("Le code n'est plus valable : demandes-en un autre."));
        else return;
        finirCode();
      }, 2000);
    });

  const permettre = (a: AppareilAssocie, droits: Parameters<typeof api.permettreAppareil>[1]) =>
    void agir(() => api.permettreAppareil(a.id, droits));
  const retirer = (a: AppareilAssocie) =>
    void agir(async () => {
      const e = await api.retirerAppareil(a.id);
      setFait(tr("« {nom} » n'a plus accès à Binome.", { nom: a.nom }));
      return e;
    });
  /** Se retirer soi-même : la suite se lit sur la page, qui change. */
  const partir = (a: AppareilAssocie) =>
    void agir(async () => {
      if (depart() === "droit") {
        await api.permettreAppareil(a.id, { proprietaire: false });
        await relireMoi();
      } else {
        await api.retirerAppareil(a.id);
        location.reload();
      }
    });
  const lu = () => (etat.error ? undefined : etat.latest);

  return (
    <section class="acces">
      <Groupe titre={tr("Accès depuis un téléphone")} aide={tr("Seuls les appareils que tu associes entrent, en HTTPS, jamais depuis Internet.")}>
        <Show when={lu()} fallback={<p class="liste-vide">{etat.error ? errorText(etat.error) : tr("Chargement…")}</p>}>
          {(e) => {
            const m = () => mode() ?? e().reglages.mode;
            const ouvert = () => e().adresse !== null;
            const absent = () => (!ouvert() && m() === "tailscale" ? manque(e().tailscale) : null);
            const sansReseau = () => !ouvert() && m() === "certificat" && e().adresses.length === 0;
            const pret = () => absent() === null && !sansReseau();
            return (
              <>
                <Show
                  when={moi().surLaMachine}
                  fallback={
                    <p class="acces-note acces-ailleurs">{tr("L'accès s'ouvre, se ferme et se règle sur la machine où tourne Binome : le fermer d'ici te couperait sans retour.")}</p>
                  }
                >
                  <Ligne
                    nom={tr("Comment le téléphone joint Binome")}
                    aide={m() === "tailscale" ? tr("Tailscale relie tes appareils entre eux, chez toi comme dehors. Gratuit pour un usage personnel.") : undefined}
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
                              {fragments(tr("Installe Tailscale sur cette machine et sur le téléphone : <a>tailscale.com/download</a>")).map((f) =>
                                f.balise ? (
                                  <a href="https://tailscale.com/download" target="_blank" rel="noreferrer">
                                    {f.texte}
                                  </a>
                                ) : (
                                  f.texte
                                ),
                              )}
                            </li>
                          </Show>
                          <li>
                            {avecCode(tr("Connecte-le sur les deux, avec le même compte (sur cette machine : <code>sudo tailscale up</code>)."))}
                          </li>
                        </ol>
                        <button class="petit" disabled={etat.loading} onClick={() => void refetch()}>
                          {etat.loading ? tr("Vérification…") : tr("C'est fait, vérifier")}
                        </button>
                      </div>
                    )}
                  </Show>
                  <Show when={sansReseau()}>
                    <p class="acces-note">{tr("Cette machine n'est sur aucun réseau local : connecte-la au même Wi-Fi que le téléphone.")}</p>
                  </Show>
                  <Show when={pret()}>
                  <Ligne nom={m() === "tailscale" ? tr("Nom de cette machine dans Tailscale") : tr("Adresse de cette machine sur le réseau")}>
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
                  <Ligne nom={tr("Aperçus d'applications à la fois")} aide={tr("Chacun prend un port de cette machine.")}>
                    {(l) => (
                      <Nombre {...l} min={0} max={8} disabled={ouvert()} valeur={apercus() ?? e().reglages.apercus} onChange={setApercus} />
                    )}
                  </Ligne>
                  </Show>
                </Show>
                <Show when={ouvert() && m() === "certificat"}>
                  <p class="acces-note">
                    {avecCode(
                      tr(
                        "Une fois par téléphone, avant de l'associer : ouvre-y <code>{adresse}/certificat-binome.crt</code> malgré l'avertissement, puis installe ce certificat dans ses réglages de sécurité.",
                        { adresse: e().adresse },
                      ),
                    )}
                  </p>
                </Show>
                <Show when={!ouvert() && m() === "tailscale" && erreur() && e().tailscale.commandes.length > 0}>
                  <details class="acces-note">
                    <summary>{tr("Les commandes que Binome lance")}</summary>
                    <pre class="small">{e().tailscale.commandes.join("\n")}</pre>
                  </details>
                </Show>
                <Show when={ouvert()}>
                  <Ligne nom={tr("Le prochain appareil est à moi")} aide={tr("Il pourra tout faire dans Binome, terminal compris, et associer d'autres appareils. Jamais pour quelqu'un d'autre.")}>
                    {(l) => (
                      <input
                        {...l}
                        type="checkbox"
                        checked={aMoi()}
                        disabled={occupe()}
                        onChange={(x) => {
                          setAMoi(x.currentTarget.checked);
                          // Le droit va avec le code : celui à l'écran ne vaut plus.
                          if (code()) void demanderCode();
                        }}
                      />
                    )}
                  </Ligne>
                </Show>
                <div class="groupe-pied">
                  <Show when={e().adresse}>
                    {(a) => (
                      <p role="status">
                        {avecCode(tr("Ouvert à l'adresse <code>{adresse}</code>", { adresse: a() }))}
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
                        {occupe() ? tr("Ouverture…") : tr("Ouvrir l'accès")}
                      </button>
                    }
                  >
                    <Show when={moi().surLaMachine}>
                      <button disabled={occupe()} onClick={() => regler(e(), false)}>{tr("Fermer l'accès")}</button>
                    </Show>
                    <button class="primaire" disabled={occupe()} onClick={demanderCode}>{tr("Associer un appareil")}</button>
                  </Show>
                </div>
                <datalist id="adresses-du-pc">
                  <For each={m() === "certificat" ? e().adresses : []}>{(a) => <option value={a} />}</For>
                </datalist>
                <Show when={code()}>
                  {(c) => (
                    <div class="acces-code">
                      <img alt={tr("QR à lire avec l'appareil photo du téléphone")} src={`data:image/svg+xml,${encodeURIComponent(c().qr)}`} />
                      <div>
                        <p>{tr("Lis ce QR avec le téléphone, ou ouvre l'adresse ci-dessus et tape ce code :")}</p>
                        <p class="mono acces-chiffres">{grouper(c().code)}</p>
                        <p class="muted small">
                          {c().proprietaire
                            ? tr("Il sert une fois et vaut cinq minutes. L'appareil qui le donne sera à toi : garde ce code pour toi.")
                            : tr("Il sert une fois et vaut cinq minutes.")}
                        </p>
                        <button onClick={finirCode}>{tr("Terminé")}</button>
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
            <p class="acces-note">{tr("Aucun appareil associé : personne n'entre encore.")}</p>
          </Show>
        }
      >
        <Groupe nu titre={tr("Appareils associés")} aide={tr("Un appareil « à moi » peut tout faire comme sur la machine où tourne Binome, et associer d'autres appareils.")}>
          <ul class="liste-reglages">
            <For each={lu()!.appareils}>
              {(a) => (
                <LigneAppareil
                  a={a}
                  tous={lu()!.appareils}
                  occupe={occupe()}
                  depart={a.cetAppareil ? depart() : null}
                  onDepart={setDepart}
                  onPartir={() => partir(a)}
                  onPermettre={(d) => permettre(a, d)}
                  onRetirer={() => retirer(a)}
                />
              )}
            </For>
          </ul>
        </Groupe>
      </Show>
    </section>
  );
}

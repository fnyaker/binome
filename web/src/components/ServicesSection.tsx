import { For, Show, createEffect, createResource, createSignal, onCleanup } from "solid-js";

import { type ServiceRelie, type ServicesRelies, api } from "../api";
import { errorText } from "../dossiers";
import { type Saisie, detail, etat, faute, identifiantRequis, saisieDe, saisieNeuve, voulu } from "../services";
import "../services.css";
import BoutonCopier from "./BoutonCopier";
import { Confirmer } from "./Champs";
import Icone from "./Icone";
import Ligne, { Groupe } from "./Ligne";
import { fragments, tr } from "../langues/langue";

/** Pendant que l'humain est sur la page du service. */
const RELECTURE = 1500;

/** Rubrique « Services reliés » : mail, agenda, fichiers, Notion ou un autre,
 * par la page de connexion du service (docs/services-relies.md). */
export default function ServicesSection(props: {
  /** Les serveurs MCP des réglages ont changé. */
  onChange: () => unknown;
}) {
  const [lus, { mutate }] = createResource(() => api.servicesRelies());
  const [saisie, setSaisie] = createSignal<Saisie | null>(null);
  /** Les pages ouvertes, par service : un navigateur peut bloquer l'onglet. */
  const [pages, setPages] = createSignal<Record<string, string>>({});
  const [colle, setColle] = createSignal("");
  const [fait, setFait] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const lu = () => (lus.error ? undefined : lus.latest);
  const service = (id: string) => lu()?.services.find((s) => s.id === id);

  /** L'état du moteur ; dit ce qui vient d'aboutir. */
  const suivre = (e: ServicesRelies) => {
    const avant = lu()?.services ?? [];
    mutate(e);
    for (const s of e.services) {
      if (s.attend || !avant.some((a) => a.id === s.id && a.attend)) continue;
      if (s.relie && !s.erreur && !s.aRelier) setFait(tr("{nom} est relié.", { nom: s.nom }));
      void props.onChange();
    }
  };
  const agir = async (f: () => Promise<void>) => {
    setErreur(null);
    setFait(null);
    setOccupe(true);
    try {
      await f();
      return true;
    } catch (e) {
      setErreur(errorText(e));
      return false;
    } finally {
      setOccupe(false);
    }
  };
  const attend = () => lu()?.services.some((s) => s.attend) ?? false;
  createEffect(() => {
    if (!attend()) return;
    const relire = async () => {
      if (occupe()) return;
      const e = await api.servicesRelies().catch(() => undefined);
      if (e && !occupe()) suivre(e);
    };
    const minuteur = setInterval(relire, RELECTURE);
    onCleanup(() => clearInterval(minuteur));
  });

  const ouvrir = (s: Saisie) => {
    setErreur(null);
    setFait(null);
    setSaisie(s);
  };
  const changer = (c: Partial<Saisie>) => setSaisie({ ...saisie()!, ...c });
  const envoyer = (e: Event) => {
    e.preventDefault();
    const d = saisie()!;
    const manque = faute(d, service(d.id));
    if (manque) return setErreur(manque);
    // Ouvert pendant le clic, sinon le navigateur le bloque.
    const onglet = window.open("", "_blank");
    const { id, corps } = voulu(d);
    return agir(async () => {
      const { page } = await api.relierService(id, corps);
      setPages({ ...pages(), [id]: page });
      if (onglet) {
        onglet.opener = null;
        onglet.location.href = page;
      }
      setSaisie(null);
      setColle("");
      mutate(await api.servicesRelies());
    }).then((bon) => {
      if (!bon) onglet?.close();
    });
  };
  const abandonner = (s: ServiceRelie) => agir(async () => void mutate(await api.abandonnerService(s.id)));
  const delier = (s: ServiceRelie) =>
    agir(async () => {
      mutate(await api.delierService(s.id));
      setFait(tr("{nom} n'est plus relié.", { nom: s.nom }));
      void props.onChange();
    });
  const coller = (e: Event) => {
    e.preventDefault();
    return agir(async () => suivre(await api.collerRetour(colle())));
  };

  const Attente = (p: { s: ServiceRelie }) => (
    <div class="service-attente">
      <p role="status">
        {tr("Donne ton accord sur la page de {nom}.", { nom: p.s.nom })}{" "}<Show when={!lu()!.aColler}>{tr("Cet écran se met à jour tout seul.")}</Show>
      </p>
      <Show when={lu()!.aColler}>
        <form class="service-coller" aria-label={tr("Adresse de retour")} onSubmit={coller}>
          <label>
            {tr("Après ton accord, une page ne s'ouvre pas : c'est normal ici. Copie son adresse et colle-la.")}
            <input class="mono" placeholder="http://127.0.0.1…" value={colle()} onInput={(e) => setColle(e.currentTarget.value)} />
          </label>
          <button type="submit" disabled={occupe() || colle().trim() === ""}>{tr("Terminer")}</button>
        </form>
      </Show>
      <Erreur />
      <div class="service-gestes">
        <Show when={pages()[p.s.id]}>
          {(page) => (
            <a class="connexion-lien" href={page()} target="_blank" rel="noopener noreferrer">{tr("Ouvrir la page de {nom}", { nom: p.s.nom })}</a>
          )}
        </Show>
        <button type="button" disabled={occupe()} onClick={() => void abandonner(p.s)}>{tr("Annuler")}</button>
      </div>
    </div>
  );

  const Identifiant = (p: { d: Saisie; s?: ServiceRelie }) => {
    const google = () => p.s?.id === "google";
    const declarer = () => (google() ? lu()!.google.retour : lu()!.retour);
    return (
      <>
        <div class="service-etapes">
          <Show
            when={google()}
            fallback={<p>{tr("Seulement si le service refuse Binome : crée une application chez lui, avec ce retour, et colle ce qu'il donne.")}</p>}
          >
            <p>{tr("Google demande une chose de plus, une seule fois : un identifiant à toi, qui ne marche qu'avec ton compte.")}</p>
            <ol>
              <li>
                {fragments(tr("<a>Ouvre la page de Google</a> et crée l'identifiant en mode personnel.")).map((f) =>
                  f.balise ? (
                    <a href={lu()!.google.page} target="_blank" rel="noopener noreferrer">
                      {f.texte}
                    </a>
                  ) : (
                    f.texte
                  ),
                )}
              </li>
              <Show when={declarer()}>
                <li>{tr("Déclare-y l'adresse de retour ci-dessous.")}</li>
              </Show>
              <li>{tr("Colle ici l'identifiant et le secret qu'elle affiche.")}</li>
            </ol>
          </Show>
          <Show when={declarer()}>
            {(adresse) => (
              <div class="machines-commande">
                <code>{adresse()}</code>
                <BoutonCopier texte={adresse} libelle={tr("Copier l'adresse de retour")} />
              </div>
            )}
          </Show>
        </div>
        <Ligne nom={tr("Identifiant")}>
          {(l) => <input {...l} class="mono" autocomplete="off" value={p.d.client} onInput={(e) => changer({ client: e.currentTarget.value })} />}
        </Ligne>
        <Ligne nom={tr("Secret")} aide={tr("Gardé dans le trousseau, jamais montré.")}>
          {(l) => (
            <input {...l} class="mono" type="password" autocomplete="off" value={p.d.secret} onInput={(e) => changer({ secret: e.currentTarget.value })} />
          )}
        </Ligne>
      </>
    );
  };

  const Formulaire = (p: { d: Saisie; s?: ServiceRelie }) => (
    <form class="service-form" aria-label={p.s ? tr("Relier {nom}", { nom: p.s.nom }) : tr("Relier un autre service")} onSubmit={envoyer}>
      <Show when={!p.s}>
        <Ligne nom={tr("Nom")} aide={tr("Celui que verront les agents.")}>
          {(l) => <input {...l} placeholder={tr("linear")} value={p.d.nom} onInput={(e) => changer({ nom: e.currentTarget.value })} />}
        </Ligne>
        <Ligne nom={tr("Adresse")} aide={tr("Celle de son serveur MCP, donnée dans son aide.")} large>
          {(l) => (
            <input {...l} class="mono" placeholder="https://mcp.linear.app/mcp" value={p.d.adresse} onInput={(e) => changer({ adresse: e.currentTarget.value })} />
          )}
        </Ligne>
      </Show>
      <Show when={(p.s?.parties.length ?? 0) > 1}>
        <Ligne nom={tr("Ce que les agents voient")} sansChamp>
          {() => (
            <div class="service-parties" role="group" aria-label={tr("Ce que les agents voient")}>
              <For each={p.s!.parties}>
                {(x) => (
                  <label>
                    <input
                      type="checkbox"
                      checked={p.d.parties.includes(x.id)}
                      onChange={(e) => changer({ parties: e.currentTarget.checked ? [...p.d.parties, x.id] : p.d.parties.filter((y) => y !== x.id) })}
                    />
                    {x.nom}
                  </label>
                )}
              </For>
            </div>
          )}
        </Ligne>
      </Show>
      <Ligne
        nom={tr("Laisser les agents y écrire")}
        aide={p.s?.id === "google" ? tr("Ils préparent des brouillons, sans pouvoir envoyer un mail, et changent l'agenda et leurs fichiers.") : tr("Sinon, ils ne font que lire.")}
      >
        {(l) => <input {...l} type="checkbox" checked={p.d.ecriture} onChange={(e) => changer({ ecriture: e.currentTarget.checked })} />}
      </Ligne>
      <Ligne nom={tr("Donner à tous les agents")} aide={tr("Sinon, choisis-les dans les réglages de chaque projet, « Serveurs MCP ».")}>
        {(l) => <input {...l} type="checkbox" checked={p.d.tous} onChange={(e) => changer({ tous: e.currentTarget.checked })} />}
      </Ligne>
      <Show
        when={identifiantRequis(p.s)}
        fallback={
          <Show when={!p.s?.livre || p.s.id === "google"}>
            <details class="service-identifiant">
              <summary>{p.s?.id === "google" ? tr("Changer d'identifiant Google") : tr("Le service demande un identifiant")}</summary>
              <Identifiant d={p.d} s={p.s} />
            </details>
          </Show>
        }
      >
        <Identifiant d={p.d} s={p.s} />
      </Show>
      <div class="groupe-pied">
        <Erreur />
        <button type="button" onClick={() => setSaisie(null)}>{tr("Annuler")}</button>
        <button type="submit" class="primaire" disabled={occupe()}>
          {occupe() ? tr("Un instant…") : p.s ? tr("Continuer chez {nom}", { nom: p.s.nom }) : tr("Continuer")}
        </button>
      </div>
    </form>
  );
  const Erreur = () => (
    <Show when={erreur()}>
      {(t) => (
        <p class="error small" role="alert">
          {t()}
        </p>
      )}
    </Show>
  );

  const ligne = (id: string) => (
    <Show when={service(id)}>
      {(s) => (
        <li data-service={id}>
          <div class="element-texte">
            <span class="machines-nom">
              <span class="element-nom">{s().nom}</span>
              <Show when={etat(s())}>
                {(e) => (
                  <span class="chip" classList={{ ready: s().relie && !s().aRelier && !s().attend }}>
                    {e()}
                  </span>
                )}
              </Show>
            </span>
            <span class="ligne-aide">{detail(s())}</span>
          </div>
          <Show when={!s().attend && saisie()?.id !== id}>
            <div class="element-actions">
              <button
                class="petit"
                classList={{ primaire: !s().relie || s().aRelier }}
                aria-label={`${s().relie && !s().aRelier ? tr("Modifier") : tr("Relier")} ${s().nom}`}
                disabled={occupe()}
                onClick={() => ouvrir(saisieDe(s()))}
              >
                {s().relie && !s().aRelier ? tr("Modifier") : tr("Relier")}
              </button>
              <Show when={s().relie}>
                <Confirmer nom={tr("Délier")} titre={tr("Délier {nom}", { nom: s().nom })} confirme={tr("Délier pour de bon")} disabled={occupe()} onOui={() => void delier(s())} />
              </Show>
            </div>
          </Show>
          <Show when={s().erreur && !s().attend && saisie()?.id !== id}>
            <p class="service-faute error small" role="alert">
              {s().erreur}
            </p>
          </Show>
          <Show when={s().attend}>
            <Attente s={s()} />
          </Show>
          <Show when={saisie()?.id === id && saisie()}>{(d) => <Formulaire d={d()} s={s()} />}</Show>
        </li>
      )}
    </Show>
  );
  // Par nom, pour qu'une relecture ne refasse pas les lignes.
  const ids = () => (lu()?.services ?? []).map((s) => s.id).join(" ").split(" ").filter(Boolean);

  return (
    <section class="services">
      <Groupe
        cle={tr("Services reliés")}
        titre={tr("Tes comptes")}
        aide={tr("Tu te connectes sur la page du service, sans jeton à copier. Les agents passent par Binome et ne voient jamais l'accès.")}
      >
        <Show when={lu()} fallback={<p class="liste-vide">{lus.error ? errorText(lus.error) : tr("Chargement…")}</p>}>
          <ul class="machines-liste">
            <For each={ids()}>{ligne}</For>
          </ul>
          <Show when={saisie()?.id === "" && saisie()}>{(d) => <Formulaire d={d()} />}</Show>
          <Show when={saisie() === null}>
            <div class="groupe-pied">
              <Show when={fait()}>{(t) => <p role="status">{t()}</p>}</Show>
              <Show when={!attend()}>
                <Erreur />
              </Show>
              <button onClick={() => ouvrir(saisieNeuve())}>
                <Icone nom="plus" taille={16} />
                {tr("Relier un autre service")}
              </button>
            </div>
          </Show>
        </Show>
      </Groupe>
    </section>
  );
}

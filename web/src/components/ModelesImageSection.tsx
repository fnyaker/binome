import { For, Show, createSignal, onCleanup, onMount } from "solid-js";

import { errorText } from "../dossiers";
import { DEPARTS, type ModeleImage, type ModelePret, fauteModele, idModele, rangerModeles } from "../image";
import { MODELES_CHANGES, modelesImage } from "../imageApi";
import { Choix, Confirmer } from "./Champs";
import Icone from "./Icone";
import Ligne, { Groupe } from "./Ligne";
import { tr, trn } from "../langues/langue";

const SORTES: { valeur: ModeleImage["sorte"]; libelle: string }[] = [
  { valeur: "openai", libelle: tr("API d'OpenAI (et serveurs compatibles)") },
  { valeur: "gemini", libelle: tr("API de Google Gemini") },
];

/** « Modèles d'images » dans les réglages (docs/images.md § 4) : les services et
 * serveurs dont se sert la carte Image. La clé va au trousseau du système.
 * `onChange` reçoit la nouvelle liste et rend l'erreur du moteur, ou `null`. */
export default function ModelesImageSection(props: { modeles: ModeleImage[]; onChange: (liste: ModeleImage[]) => Promise<string | null> }) {
  const [prets, setPrets] = createSignal<ModelePret[]>([]);
  const [saisie, setSaisie] = createSignal<ModeleImage | null>(null);
  const [aide, setAide] = createSignal<string>();
  const [cle, setCle] = createSignal("");
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [envoi, setEnvoi] = createSignal(false);
  /** L'essai de ce qui est saisi (`""`) ou d'un modèle de la liste. */
  const [essai, setEssai] = createSignal<{ id: string; modeles?: string[]; faute?: string } | null>(null);
  let coupure: AbortController | undefined;
  onCleanup(() => coupure?.abort());

  const relire = async () => {
    try {
      setPrets(await modelesImage.liste());
    } catch (e) {
      setErreur(errorText(e));
    }
  };
  onMount(relire);
  const gardee = (id: string) => prets().some((p) => p.id === id && p.cle);
  /** Tout est enregistré : les cartes Image relisent leur liste. */
  const fini = async () => {
    window.dispatchEvent(new CustomEvent(MODELES_CHANGES));
    await relire();
  };

  const arreterEssai = () => {
    coupure?.abort();
    coupure = undefined;
    setEssai(null);
  };
  const essayer = async (id: string, m: ModeleImage, valeur: string) => {
    arreterEssai();
    setErreur(null);
    const c = (coupure = new AbortController());
    setEssai({ id });
    try {
      const modeles = rangerModeles(await modelesImage.essayer(m, valeur, c.signal));
      if (coupure !== c) return;
      setEssai({ id, modeles });
      if (id === "" && modeles.length === 1 && !saisie()?.modele) changer({ modele: modeles[0] });
    } catch (e) {
      if (coupure === c) setEssai({ id, faute: errorText(e) });
    }
  };
  const enEssai = (id: string) => {
    const e = essai();
    return e?.id === id && !e.modeles && !e.faute;
  };

  const fermer = () => {
    setSaisie(null);
    setAide(undefined);
    setCle("");
    setErreur(null);
    arreterEssai();
  };
  const ouvrir = (m: ModeleImage, mot?: string) => {
    fermer();
    setSaisie(m);
    setAide(mot);
  };
  const changer = (plus: Partial<ModeleImage>) => setSaisie((s) => s && { ...s, ...plus });
  const neuf = () => !props.modeles.some((m) => m.id === saisie()!.id);
  const nette = (): ModeleImage => {
    const s = saisie()!;
    return { ...s, nom: s.nom.trim(), adresse: s.adresse.trim().replace(/\/+$/, ""), modele: s.modele.trim() };
  };
  const enregistrer = async (e: Event) => {
    e.preventDefault();
    const m = nette();
    const faute = fauteModele(m);
    if (faute) return setErreur(faute);
    if (envoi()) return;
    setEnvoi(true);
    try {
      const refus = await props.onChange(neuf() ? [...props.modeles, m] : props.modeles.map((x) => (x.id === m.id ? m : x)));
      if (refus !== null) return setErreur(refus);
      if (cle().trim()) await modelesImage.garderCle(m.id, cle().trim());
      fermer();
      await fini();
    } catch (x) {
      // Le modèle est dans la liste ; sa clé, non : la saisie reste, pour réessayer.
      setErreur(errorText(x));
    } finally {
      setEnvoi(false);
    }
  };
  const essayerSaisie = () => {
    const m = nette();
    const faute = fauteModele(m, true);
    if (faute) return setErreur(faute);
    void essayer("", m, cle().trim());
  };
  const sansCle = async (id: string) => {
    setErreur(null);
    try {
      await modelesImage.retirerCle(id);
      await fini();
      return true;
    } catch (e) {
      setErreur(errorText(e));
      return false;
    }
  };
  const retirer = async (m: ModeleImage) => {
    if (gardee(m.id) && !(await sansCle(m.id))) return;
    setErreur(await props.onChange(props.modeles.filter((x) => x.id !== m.id)));
    if (essai()?.id === m.id) arreterEssai();
    await fini();
  };

  const Essai = (p: { id: string }) => (
    <Show when={essai()?.id === p.id && essai()}>
      {(e) => (
        <div class="essai-mcp">
          <Show when={enEssai(p.id)}>
            <p class="small" role="status">{tr("Essai en cours… Rien n'est créé ni payé.")}</p>
            <button type="button" class="petit discret" onClick={arreterEssai}>{tr("Arrêter")}</button>
          </Show>
          <Show when={e().faute}>
            <p class="error small" role="alert">
              {e().faute}
            </p>
          </Show>
          <Show when={e().modeles}>
            {(l) => (
              <p class="small" role="status">
                {l().length > 0 ? trn(l().length, "Ça marche : {n} modèle.", "Ça marche : {n} modèles.") : tr("Le serveur répond, mais ne dit pas ses modèles : écris le nom toi-même.")}
                <Show when={p.id && l().length > 0 && !l().includes(props.modeles.find((m) => m.id === p.id)!.modele)}>
                  {" "}
                  {tr("Celui que tu as choisi n'y est pas : modifie-le.")}
                </Show>
              </p>
            )}
          </Show>
        </div>
      )}
    </Show>
  );
  const Erreur = () => (
    <Show when={erreur()}>
      <p class="error small" role="alert">
        {erreur()}
      </p>
    </Show>
  );
  const proposes = () => (essai()?.id === "" ? (essai()!.modeles ?? []) : []);

  return (
    <section class="modeles-image">
      <Groupe
        titre={tr("Modèles d'images")}
        nu
        aide={tr("Pour créer une image ou la redessiner, dans la carte Image. Un modèle en ligne reçoit ta description, et l'image à changer ; un agent te demande avant de s'en servir.")}
      >
        <Show when={!saisie()}>
          <Erreur />
        </Show>
        <ul class="liste-reglages">
          <For each={props.modeles}>
            {(m) => (
              <li data-modele-image={m.id}>
                <div class="element-texte">
                  <span class="element-nom">{m.nom}</span>
                  <span class="mono small muted chemin">
                    {m.modele} · {m.adresse}
                  </span>
                  <span class="ligne-aide">{gardee(m.id) ? tr("Clé gardée dans le trousseau") : tr("Sans clé")}</span>
                </div>
                <div class="element-actions">
                  <button class="petit discret" aria-label={tr("Essayer {nom}", { nom: m.nom })} disabled={enEssai(m.id)} onClick={() => void essayer(m.id, m, "")}>{tr("Essayer")}</button>
                  <button class="petit discret" aria-label={tr("Modifier {nom}", { nom: m.nom })} onClick={() => ouvrir({ ...m })}>{tr("Modifier")}</button>
                  <Confirmer nom={tr("Retirer")} titre={tr("Retirer {nom}", { nom: m.nom })} confirme={tr("Retirer pour de bon")} onOui={() => void retirer(m)} />
                </div>
                <Essai id={m.id} />
              </li>
            )}
          </For>
          <Show when={props.modeles.length === 0}>
            <li class="liste-vide">{tr("Aucun modèle : rien ne part nulle part. Les outils et les scripts de la carte Image marchent sans.")}</li>
          </Show>
        </ul>
        <Show when={!saisie()}>
          <div class="groupe-pied" role="group" aria-label={tr("Ajouter un modèle d'images")}>
            <span class="ligne-aide">{tr("Ajouter :")}</span>
            <For each={DEPARTS}>
              {(d) => (
                <button
                  class="petit"
                  title={d.aide}
                  onClick={() => ouvrir({ id: idModele(d.nom, props.modeles), nom: d.nom, sorte: d.sorte, adresse: d.adresse, modele: "" }, d.aide)}
                >
                  <Icone nom="plus" taille={16} />
                  {d.nom}
                </button>
              )}
            </For>
          </div>
        </Show>
      </Groupe>
      <Show when={saisie()}>
        {(s) => (
          <Groupe titre={neuf() ? tr("Nouveau modèle d'images") : tr("Modifier « {nom} »", { nom: props.modeles.find((m) => m.id === s().id)?.nom ?? "" })} aide={aide()}>
            <form aria-label={tr("Modèle d'images")} onSubmit={enregistrer}>
              <Ligne nom={tr("Nom")} cle={tr("Nom du modèle d'images")}>
                {(l) => <input {...l} value={s().nom} onInput={(e) => changer({ nom: e.currentTarget.value })} />}
              </Ligne>
              <Ligne nom={tr("Langage du serveur")}>
                {(l) => <Choix {...l} valeur={s().sorte} options={SORTES} onChange={(v) => changer({ sorte: v as ModeleImage["sorte"] })} />}
              </Ligne>
              <Ligne nom={tr("Adresse")} large>
                {(l) => <input {...l} class="mono" inputmode="url" spellcheck={false} value={s().adresse} onInput={(e) => changer({ adresse: e.currentTarget.value })} />}
              </Ligne>
              <Ligne nom={tr("Clé")} aide={tr("Elle va au trousseau du système et ne s'affiche plus. Un serveur sur ce PC s'en passe souvent.")} large>
                {(l) => (
                  <>
                    <input
                      {...l}
                      type="password"
                      autocomplete="new-password"
                      placeholder={gardee(s().id) ? tr("Gardée : laisse vide pour ne pas la changer") : ""}
                      value={cle()}
                      onInput={(e) => setCle(e.currentTarget.value)}
                    />
                    <Show when={gardee(s().id)}>
                      <Confirmer nom={tr("Oublier la clé")} confirme={tr("Oublier pour de bon")} onOui={() => void sansCle(s().id)} />
                    </Show>
                  </>
                )}
              </Ligne>
              <Ligne nom={tr("Modèle||IA")} aide={tr("Son nom exact pour le serveur. « Essayer » demande ceux qu'il a.")} large>
                {(l) => <input {...l} class="mono" spellcheck={false} value={s().modele} onInput={(e) => changer({ modele: e.currentTarget.value })} />}
              </Ligne>
              <Show when={proposes().length > 0}>
                <Ligne nom={tr("Modèles du serveur")} large>
                  {(l) => (
                    <Choix
                      {...l}
                      brut
                      valeur={proposes().includes(s().modele) ? s().modele : ""}
                      options={[{ valeur: "", libelle: tr("Choisir…") }, ...proposes().map((n) => ({ valeur: n, libelle: n }))]}
                      onChange={(modele) => modele && changer({ modele })}
                    />
                  )}
                </Ligne>
              </Show>
              <Essai id="" />
              <div class="groupe-pied">
                <Erreur />
                <button type="button" disabled={enEssai("")} onClick={essayerSaisie}>{tr("Essayer")}</button>
                <button type="button" onClick={fermer}>{tr("Annuler")}</button>
                <button type="submit" class="primaire" disabled={envoi()}>{tr("Enregistrer le modèle")}</button>
              </div>
            </form>
          </Groupe>
        )}
      </Show>
    </section>
  );
}

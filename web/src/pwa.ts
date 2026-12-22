// L'application installable (docs/telephone.md). Le service worker
// (public/sw.js) ne sert que la page « Le PC est injoignable ».

type Fenetre = {
  isSecureContext: boolean;
  navigator: { serviceWorker?: { register(url: string): Promise<unknown> } };
};

export async function enregistrerServiceWorker(w: Fenetre) {
  if (!w.isSecureContext) return;
  // Refusé (navigation privée, réglage du navigateur) : Binome marche sans.
  await w.navigator.serviceWorker?.register("/sw.js").catch(() => {});
}

// Ce que Chromium reçoit dans les tests navigateur, et le son de son micro.

/** Les options de Chromium ; `micro` : le WAV que lit le micro simulé, en boucle. */
export const options = (micro: string) => [
  // Isolation des sites : le Chromium « shell » de la CI ne l'a pas par
  // défaut, un navigateur de bureau si. Sans elle, une carte qui boucle fige
  // aussi l'interface (e2e/cartes.spec.ts).
  "--site-per-process",
  // Le nom du PC dans Tailscale mène au relais de e2e/acces.spec.ts.
  "--host-resolver-rules=MAP pc.exemple.ts.net 127.0.0.3",
  // Aucun test ne sort du PC : un proxy du système n'a rien à faire ici.
  "--proxy-server=direct://",
  // Micro simulé, accordé sans demander (e2e/voix.spec.ts).
  "--use-fake-device-for-media-stream",
  "--use-fake-ui-for-media-stream",
  `--use-file-for-fake-audio-capture=${micro}`,
  // Partage d'écran : l'onglet lui-même, sans demander (e2e/captures.spec.ts).
  "--auto-accept-this-tab-capture",
  "--auto-select-tab-capture-source-by-title=Binome",
];

/** Un WAV mono 16 bits : des morceaux de `[secondes, un la à 440 Hz ou un silence]`. */
export function son(frequence: number, morceaux: [number, boolean][]): Buffer {
  const echantillons = morceaux.flatMap(([secondes, la]) =>
    Array.from({ length: Math.round(frequence * secondes) }, (_, i) =>
      la ? Math.round(12_000 * Math.sin((2 * Math.PI * 440 * i) / frequence)) : (i % 2) * 8,
    ),
  );
  const n = echantillons.length;
  const b = Buffer.alloc(44 + 2 * n);
  b.write("RIFF", 0);
  b.writeUInt32LE(36 + 2 * n, 4);
  b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20);
  b.writeUInt16LE(1, 22);
  b.writeUInt32LE(frequence, 24);
  b.writeUInt32LE(frequence * 2, 28);
  b.writeUInt16LE(2, 32);
  b.writeUInt16LE(16, 34);
  b.write("data", 36);
  b.writeUInt32LE(2 * n, 40);
  echantillons.forEach((v, i) => b.writeInt16LE(v, 44 + 2 * i));
  return b;
}

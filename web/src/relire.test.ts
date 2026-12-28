import { expect, test } from "vitest";
import { relire } from "./relire";

/** Des lectures qui rendent ces valeurs, et les pauses faites avant chacune. */
function banc(valeurs: number[]) {
  const pauses: number[] = [];
  const lire = async () => valeurs[Math.min(pauses.length, valeurs.length) - 1]!;
  return { pauses, voir: () => relire(lire, (v) => v > 2, async (ms) => pauses.push(ms)) };
}

test("dès que le moteur a rangé la suite, on s'arrête", async () => {
  const vite = banc([3]);
  expect(await vite.voir()).toBe(3);
  expect(vite.pauses).toEqual([300]);
  const lent = banc([2, 2, 4]);
  expect(await lent.voir()).toBe(4);
  expect(lent.pauses).toEqual([300, 600, 1200]);
});

test("rien ne vient : on s'espace, puis on rend ce qu'il y a", async () => {
  const b = banc([2]);
  expect(await b.voir()).toBe(2);
  expect(b.pauses).toEqual([300, 600, 1200, 2400, 4800]);
});

test("la pause est une vraie attente", async () => {
  const debut = performance.now();
  await relire(async () => 1, () => true);
  expect(performance.now() - debut).toBeGreaterThan(250);
});

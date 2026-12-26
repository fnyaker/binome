import { createRoot } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { type ContexteFichier, creerPlace } from "./contexte";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

function monter() {
  const garder = vi.fn();
  return createRoot((fin) => ({ garder, fin, placer: creerPlace({ garder } as unknown as ContexteFichier) }));
}

it("la place se retient une fois, quand le geste est fini", () => {
  const { garder, placer, fin } = monter();
  placer({ y: 1 });
  vi.advanceTimersByTime(299);
  placer({ y: 2 });
  vi.advanceTimersByTime(299);
  expect(garder).not.toHaveBeenCalled();
  vi.advanceTimersByTime(1);
  expect(garder.mock.calls).toEqual([[{ y: 2 }]]);
  // Déjà retenue : partir n'y revient pas.
  fin();
  expect(garder).toHaveBeenCalledTimes(1);
});

it("quitter la page ou fermer la vue la retient tout de suite", () => {
  const { garder, placer, fin } = monter();
  placer({ y: 1 });
  window.dispatchEvent(new Event("pagehide"));
  expect(garder.mock.calls).toEqual([[{ y: 1 }]]);
  placer({ y: 2 });
  fin();
  expect(garder.mock.calls[1]).toEqual([{ y: 2 }]);
  vi.advanceTimersByTime(1000);
  expect(garder).toHaveBeenCalledTimes(2);
  // La vue partie n'écoute plus la page.
  placer({ y: 3 });
  window.dispatchEvent(new Event("pagehide"));
  expect(garder).toHaveBeenCalledTimes(2);
});

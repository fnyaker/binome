import { afterEach, expect, it, vi } from "vitest";

import { COTE_MAX, decouper, enPng } from "./decoupe";

const image = new Blob(["x"], { type: "image/png" });
const toile = (toBlob: (ok: (b: Blob | null) => void, type: string) => void) => ({ toBlob }) as unknown as HTMLCanvasElement;

afterEach(() => vi.restoreAllMocks());

it("une toile devient un PNG, ou dit qu'elle ne se laisse pas lire", async () => {
  const toBlob = vi.fn((ok: (b: Blob | null) => void) => ok(image));
  await expect(enPng(toile(toBlob))).resolves.toBe(image);
  expect(toBlob).toHaveBeenCalledWith(expect.any(Function), "image/png");
  const refus = "Cette image ne se laisse pas découper.";
  await expect(enPng(toile((ok) => ok(null)))).rejects.toThrow(refus);
  await expect(
    enPng(
      toile(() => {
        throw new DOMException("toile d'une autre origine");
      }),
    ),
  ).rejects.toThrow(refus);
});

it("la zone se dessine seule, réduite si elle est trop grande", async () => {
  const drawImage = vi.fn();
  const contexte = vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage } as never);
  let taille: number[] = [];
  vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(function (this: HTMLCanvasElement, ok) {
    taille = [this.width, this.height];
    ok(image);
  });
  const source = {} as CanvasImageSource;
  await expect(decouper(source, 6400, 1000, [0.5, 0, 0.5, 1])).resolves.toBe(image);
  expect(contexte).toHaveBeenCalledWith("2d");
  expect(taille).toEqual([COTE_MAX, 500]);
  expect(drawImage).toHaveBeenCalledWith(source, 3200, 0, 3200, 1000, 0, 0, COTE_MAX, 500);
});

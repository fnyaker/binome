import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { APPUI_LONG_MS, SEUIL_PX } from "../gestes";
import { crans, creerMain, versBureau } from "./gestes";
import type { Demande } from "./messages";

const BUREAU = { largeur: 1000, hauteur: 500 };

describe("versBureau", () => {
  const boite = { left: 0, top: 0, width: 1000, height: 500 };

  it("rend le point sous le curseur", () => {
    expect(versBureau({ x: 10.7, y: 20.2 }, boite, BUREAU)).toEqual({ x: 10, y: 20, dedans: true });
  });

  it("suit l'échelle et le décalage de la toile", () => {
    const zoomee = { left: -100, top: 50, width: 2000, height: 1000 };
    expect(versBureau({ x: 0, y: 70 }, zoomee, BUREAU)).toEqual({ x: 50, y: 10, dedans: true });
  });

  it("saute les bandes noires, en haut et en bas ou sur les côtés", () => {
    const haute = { left: 10, top: 20, width: 500, height: 450 };
    // 250 px d'image au milieu de 450 : 100 de bande de chaque côté.
    expect(versBureau({ x: 10, y: 120 }, haute, BUREAU)).toEqual({ x: 0, y: 0, dedans: true });
    expect(versBureau({ x: 260, y: 245 }, haute, BUREAU)).toEqual({ x: 500, y: 250, dedans: true });
    expect(versBureau({ x: 260, y: 119 }, haute, BUREAU)).toEqual({ x: 500, y: 0, dedans: false });
    expect(versBureau({ x: 260, y: 371 }, haute, BUREAU)).toEqual({ x: 500, y: 499, dedans: false });
    const large = { left: 0, top: 0, width: 1200, height: 500 };
    expect(versBureau({ x: 100, y: 0 }, large, BUREAU)).toEqual({ x: 0, y: 0, dedans: true });
    expect(versBureau({ x: 99, y: 5 }, large, BUREAU)).toEqual({ x: 0, y: 5, dedans: false });
    expect(versBureau({ x: 1099.9, y: 5 }, large, BUREAU)).toEqual({ x: 999, y: 5, dedans: true });
    expect(versBureau({ x: 1100, y: 5 }, large, BUREAU)).toEqual({ x: 999, y: 5, dedans: false });
  });

  it("une toile sans surface ne donne rien", () => {
    expect(versBureau({ x: 0, y: 0 }, { left: 0, top: 0, width: 0, height: 0 }, BUREAU)).toBeNull();
    expect(versBureau({ x: 0, y: 0 }, boite, { largeur: 0, hauteur: 0 })).toBeNull();
  });
});

describe("crans", () => {
  it("compte pixels, lignes et pages", () => {
    expect(crans({ deltaMode: 0, deltaX: 0, deltaY: 100 })).toEqual({ dx: 0, dy: 1 });
    expect(crans({ deltaMode: 0, deltaX: -3, deltaY: 2 })).toEqual({ dx: -0.03, dy: 0.02 });
    expect(crans({ deltaMode: 1, deltaX: 3, deltaY: -6 })).toEqual({ dx: 1, dy: -2 });
    expect(crans({ deltaMode: 2, deltaX: 0, deltaY: 1 })).toEqual({ dx: 0, dy: 10 });
  });
});

describe("la main", () => {
  let parties: Demande[];
  let toile: HTMLCanvasElement;
  let champ: HTMLTextAreaElement;
  let main: ReturnType<typeof creerMain>;
  let sortie: (e: KeyboardEvent) => boolean;
  const parti = () => parties.splice(0);
  const image = () => vi.advanceTimersByTime(20);

  beforeEach(() => {
    vi.useFakeTimers();
    parties = [];
    toile = document.createElement("canvas");
    Object.assign(toile, { width: 1000, height: 500, setPointerCapture: vi.fn() });
    toile.style.touchAction = "pan-x";
    toile.getBoundingClientRect = () => ({ left: 0, top: 0, width: 500, height: 450 }) as DOMRect;
    champ = document.createElement("textarea");
    document.body.append(toile, champ);
    sortie = () => false;
    main = creerMain({ toile, clavier: champ, envoyer: (d) => void parties.push(d), sortie: (e) => sortie(e) });
    main.attacher();
  });
  afterEach(() => {
    main.detacher();
    toile.remove();
    champ.remove();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  /** Un événement sur la toile ; (x, y) est donné en points du bureau. */
  const pointer = (type: string, x: number, y: number, plus: PointerEventInit = {}) => {
    const e = new PointerEvent(type, {
      clientX: x / 2,
      clientY: 100 + y / 2,
      pointerId: 1,
      pointerType: "mouse",
      cancelable: true,
      ...plus,
    });
    toile.dispatchEvent(e);
    return e;
  };
  const souris = (x: number, y: number) => ({ t: "souris", x, y });
  const bouton = (b: string, bas: boolean) => ({ t: "bouton", bouton: b, bas });
  const touche = (code: string, bas: boolean) => ({ t: "touche", code, bas });
  const texte = (t: string) => ({ t: "texte", texte: t });

  describe("attacher et détacher", () => {
    it("rien n'est pris avant d'attacher, ni après avoir détaché", () => {
      main.detacher();
      for (const _ of [1, 2]) {
        expect(main.attachee()).toBe(false);
        expect(toile.style.touchAction).toBe("pan-x");
        expect(pointer("pointerdown", 10, 10, { buttons: 1 }).defaultPrevented).toBe(false);
        pointer("pointermove", 20, 20);
        pointer("pointerdown", 20, 20, { pointerType: "touch" });
        expect(molette({ deltaY: 100 }).defaultPrevented).toBe(false);
        expect(clavier("keydown", "KeyA", "a").defaultPrevented).toBe(false);
        const clic = new MouseEvent("mousedown", { cancelable: true });
        toile.dispatchEvent(clic);
        expect(clic.defaultPrevented).toBe(false);
        champ.dispatchEvent(new InputEvent("input", { inputType: "insertText", data: "a" }));
        champ.dispatchEvent(new CompositionEvent("compositionend", { data: "é" }));
        vi.advanceTimersByTime(APPUI_LONG_MS);
        expect(parti()).toEqual([]);
        main.attacher();
        expect(main.attachee()).toBe(true);
        expect(toile.style.touchAction).toBe("none");
        main.detacher();
      }
    });

    it("attacher deux fois ne double rien", () => {
      main.attacher();
      pointer("pointerdown", 10, 10, { buttons: 1 });
      expect(parti()).toEqual([souris(10, 10), bouton("gauche", true)]);
      main.detacher();
      expect(toile.style.touchAction).toBe("pan-x");
    });

    it("détacher relâche boutons et touches, et oublie le reste", () => {
      pointer("pointerdown", 10, 10, { buttons: 1 });
      clavier("keydown", "ShiftLeft", "Shift");
      pointer("pointermove", 30, 30, { buttons: 1 });
      parti();
      main.detacher();
      expect(parti()).toEqual([bouton("gauche", false), touche("ShiftLeft", false)]);
      main.detacher();
      image();
      expect(parti()).toEqual([]);
    });

    it("détacher oublie un doigt posé", () => {
      pointer("pointerdown", 10, 10, { pointerType: "touch" });
      main.detacher();
      vi.advanceTimersByTime(APPUI_LONG_MS);
      main.attacher();
      pointer("pointerup", 10, 10, { pointerType: "touch" });
      expect(parti()).toEqual([]);
      pointer("pointerdown", 10, 10, { pointerType: "touch", pointerId: 2 });
      pointer("pointerup", 10, 10, { pointerType: "touch", pointerId: 2 });
      expect(parti()).toHaveLength(3);
    });
  });

  describe("souris", () => {
    it("regroupe les déplacements, un par image affichée", () => {
      pointer("pointermove", 10, 10);
      pointer("pointermove", 20, 30);
      expect(parti()).toEqual([]);
      image();
      expect(parti()).toEqual([souris(20, 30)]);
      image();
      expect(parti()).toEqual([]);
      pointer("pointermove", 21, 30);
      image();
      expect(parti()).toEqual([souris(21, 30)]);
    });

    it("le bouton part tout de suite, après le déplacement en attente", () => {
      pointer("pointermove", 10, 10);
      const e = pointer("pointerdown", 40, 40, { buttons: 1 });
      expect(toile.setPointerCapture).toHaveBeenCalledWith(1);
      expect(e.defaultPrevented).toBe(false);
      expect(parti()).toEqual([souris(40, 40), bouton("gauche", true)]);
      pointer("pointermove", 60, 60, { buttons: 1 });
      pointer("pointerup", 62, 60);
      expect(parti()).toEqual([souris(62, 60), bouton("gauche", false)]);
      image();
      expect(parti()).toEqual([]);
    });

    it("connaît les trois boutons, même appuyés ensemble", () => {
      pointer("pointerdown", 0, 0, { buttons: 2 });
      // Le second bouton arrive par un déplacement.
      pointer("pointermove", 0, 0, { buttons: 6 });
      pointer("pointermove", 0, 0, { buttons: 4 });
      pointer("pointerup", 0, 0, { buttons: 0 });
      expect(parti().filter((d) => d.t === "bouton")).toEqual([
        bouton("droit", true),
        bouton("milieu", true),
        bouton("droit", false),
        bouton("milieu", false),
      ]);
      // « Précédent » n'existe pas dans le contrat.
      pointer("pointerdown", 0, 0, { buttons: 8 });
      pointer("pointerup", 0, 0);
      expect(parti().filter((d) => d.t === "bouton")).toEqual([]);
    });

    it("un bouton appuyé ailleurs n'entre pas avec le pointeur", () => {
      pointer("pointermove", 10, 10, { buttons: 1 });
      image();
      expect(parti()).toEqual([souris(10, 10)]);
    });

    it("un appui dans une bande noire ne fait rien, un relâchement si", () => {
      pointer("pointerdown", 10, -4, { buttons: 1 });
      expect(parti()).toEqual([]);
      pointer("pointerdown", 10, 0, { buttons: 1 });
      pointer("pointerup", 10, -4);
      expect(parti()).toEqual([souris(10, 0), bouton("gauche", true), souris(10, 0), bouton("gauche", false)]);
    });

    it("un geste annulé relâche", () => {
      pointer("pointerdown", 10, 10, { buttons: 1 });
      parti();
      pointer("pointercancel", 0, 0);
      expect(parti()).toEqual([bouton("gauche", false)]);
    });

    it("le clavier suit la souris, et le menu du navigateur ne s'ouvre pas", () => {
      const focus = vi.spyOn(champ, "focus");
      pointer("pointerdown", 10, 10, { buttons: 1 });
      expect(focus).toHaveBeenCalledExactlyOnceWith({ preventScroll: true });
      for (const type of ["mousedown", "contextmenu"]) {
        const e = new MouseEvent(type, { cancelable: true });
        toile.dispatchEvent(e);
        expect(e.defaultPrevented).toBe(true);
      }
    });

    it("une toile sans surface ne prend rien", () => {
      toile.getBoundingClientRect = () => ({ left: 0, top: 0, width: 0, height: 0 }) as DOMRect;
      pointer("pointerdown", 0, 0, { buttons: 1 });
      pointer("pointermove", 0, 0);
      image();
      pointer("pointerdown", 0, 0, { pointerType: "touch" });
      vi.advanceTimersByTime(APPUI_LONG_MS);
      expect(parti()).toEqual([]);
    });

    it("un relâchement compte même si la toile n'a plus de surface", () => {
      pointer("pointerdown", 0, 0, { buttons: 1 });
      parti();
      toile.getBoundingClientRect = () => ({ left: 0, top: 0, width: 0, height: 0 }) as DOMRect;
      pointer("pointerup", 0, 0);
      expect(parti()).toEqual([bouton("gauche", false)]);
    });
  });

  const molette = (plus: WheelEventInit) => {
    const e = new WheelEvent("wheel", { cancelable: true, ...plus });
    toile.dispatchEvent(e);
    return e;
  };

  describe("molette", () => {
    it("additionne les crans jusqu'à l'image suivante, après le déplacement", () => {
      expect(molette({ deltaY: 50 }).defaultPrevented).toBe(true);
      molette({ deltaY: 100, deltaX: -50 });
      pointer("pointermove", 10, 10);
      expect(parti()).toEqual([]);
      image();
      expect(parti()).toEqual([souris(10, 10), { t: "molette", dx: -0.5, dy: 1.5 }]);
      image();
      expect(parti()).toEqual([]);
      molette({ deltaX: 100 });
      image();
      expect(parti()).toEqual([{ t: "molette", dx: 1, dy: 0 }]);
    });

    it("un clic ne passe pas devant elle", () => {
      molette({ deltaY: 100 });
      pointer("pointerdown", 10, 10, { buttons: 1 });
      expect(parti().map((d) => d.t)).toEqual(["souris", "molette", "bouton"]);
    });

    it("laisse à l'appelant le pincement du pavé tactile, pas Ctrl et la molette", () => {
      expect(molette({ deltaY: 5, ctrlKey: true }).defaultPrevented).toBe(false);
      image();
      expect(parti()).toEqual([]);
      clavier("keydown", "KeyB", "b");
      expect(molette({ deltaY: 5, ctrlKey: true }).defaultPrevented).toBe(false);
      clavier("keyup", "KeyB", "b");
      parti();
      clavier("keydown", "ControlLeft", "Control");
      expect(molette({ deltaY: 100, ctrlKey: true }).defaultPrevented).toBe(true);
      image();
      expect(parti()).toEqual([touche("ControlLeft", true), { t: "molette", dx: 0, dy: 1 }]);
    });
  });

  const clavier = (type: string, code: string, key: string, plus: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent(type, { code, key, cancelable: true, bubbles: true, ...plus });
    champ.dispatchEvent(e);
    return e;
  };
  /** Appuie puis relâche. */
  const frapper = (code: string, key: string, plus: KeyboardEventInit = {}) => {
    clavier("keydown", code, key, plus);
    clavier("keyup", code, key, plus);
    return parti();
  };

  describe("clavier", () => {
    it("envoie la touche et la garde pour lui", () => {
      const page = vi.fn();
      document.addEventListener("keydown", page);
      document.addEventListener("keyup", page);
      expect(clavier("keydown", "KeyA", "a").defaultPrevented).toBe(true);
      expect(clavier("keyup", "KeyA", "a").defaultPrevented).toBe(true);
      document.removeEventListener("keydown", page);
      document.removeEventListener("keyup", page);
      expect(page).not.toHaveBeenCalled();
      expect(parti()).toEqual([touche("KeyA", true), touche("KeyA", false)]);
    });

    it("une touche tenue ne part qu'une fois", () => {
      clavier("keydown", "ArrowDown", "ArrowDown");
      expect(clavier("keydown", "ArrowDown", "ArrowDown", { repeat: true }).defaultPrevented).toBe(true);
      expect(parti()).toEqual([touche("ArrowDown", true)]);
    });

    it("une touche relâchée sans avoir été prise ne part pas", () => {
      expect(clavier("keyup", "KeyA", "a").defaultPrevented).toBe(false);
      expect(parti()).toEqual([]);
    });

    it("sur un autre clavier, la lettre tapée l'emporte sur la place de la touche", () => {
      // AZERTY : « a » est à la place du Q.
      expect(frapper("KeyQ", "a")).toEqual([touche("KeyA", true), touche("KeyA", false)]);
      expect(frapper("Semicolon", "m")).toEqual([touche("KeyM", true), touche("KeyM", false)]);
      expect(frapper("Digit2", "é")).toEqual([texte("é")]);
      expect(frapper("KeyE", "€")).toEqual([texte("€")]);
      expect(frapper("Digit6", "-")).toEqual([touche("Minus", true), touche("Minus", false)]);
      // Un raccourci aussi : Ctrl+A ne doit pas devenir Ctrl+Q.
      clavier("keydown", "ControlLeft", "Control", { ctrlKey: true });
      expect(frapper("KeyQ", "a", { ctrlKey: true })).toEqual([
        touche("ControlLeft", true),
        touche("KeyA", true),
        touche("KeyA", false),
      ]);
      // Sans équivalent : la place de la touche.
      expect(frapper("Digit2", "é", { ctrlKey: true })).toEqual([touche("Digit2", true), touche("Digit2", false)]);
      clavier("keyup", "ControlLeft", "Control");
      parti();
      expect(frapper("Digit2", "é", { metaKey: true })).toEqual([touche("Digit2", true), touche("Digit2", false)]);
    });

    it("un caractère qui veut Maj ne part en touche que si Maj est tenue", () => {
      // Clavier américain.
      clavier("keydown", "ShiftLeft", "Shift");
      expect(frapper("Digit1", "!")).toEqual([touche("ShiftLeft", true), touche("Digit1", true), touche("Digit1", false)]);
      expect(frapper("KeyA", "A")).toEqual([touche("KeyA", true), touche("KeyA", false)]);
      expect(frapper("Space", " ")).toEqual([touche("Space", true), touche("Space", false)]);
      // AZERTY : Maj+1 donne « 1 », qui n'en veut pas.
      expect(frapper("Digit1", "1")).toEqual([texte("1")]);
      clavier("keyup", "ShiftLeft", "Shift");
      expect(parti()).toEqual([touche("ShiftLeft", false)]);
      expect(frapper("Digit8", "!")).toEqual([texte("!")]);
      expect(frapper("Space", " ")).toEqual([touche("Space", true), touche("Space", false)]);
      // Une autre touche tenue n'est pas Maj.
      clavier("keydown", "KeyB", "b");
      parti();
      expect(frapper("Digit1", "1")).toEqual([touche("Digit1", true), touche("Digit1", false)]);
      clavier("keyup", "KeyB", "b");
      clavier("keydown", "ShiftRight", "Shift");
      parti();
      expect(frapper("Digit1", "!")).toEqual([touche("Digit1", true), touche("Digit1", false)]);
      // Dans un raccourci, la touche compte plus que Maj.
      expect(frapper("Digit1", "1", { ctrlKey: true })).toEqual([touche("Digit1", true), touche("Digit1", false)]);
      expect(frapper("Digit1", "1", { altKey: true })).toEqual([touche("Digit1", true), touche("Digit1", false)]);
      expect(frapper("Digit1", "1", { metaKey: true })).toEqual([touche("Digit1", true), touche("Digit1", false)]);
    });

    it("chaque signe d'un clavier américain a sa touche", () => {
      const table = {
        Backquote: "`~", Digit1: "1!", Digit2: "2@", Digit3: "3#", Digit4: "4$", Digit5: "5%", Digit6: "6^", Digit7: "7&",
        Digit8: "8*", Digit9: "9(", Digit0: "0)", Minus: "-_", Equal: "=+", BracketLeft: "[{", BracketRight: "]}",
        Backslash: "\\|", Semicolon: ";:", Quote: "'\"", Comma: ",<", Period: ".>", Slash: "/?", KeyA: "aA", KeyZ: "zZ",
      };
      for (const [code, [bas]] of Object.entries(table)) expect(frapper(code, bas)).toEqual([touche(code, true), touche(code, false)]);
      clavier("keydown", "ShiftLeft", "Shift");
      parti();
      for (const [code, [, haut]] of Object.entries(table)) expect(frapper(code, haut)).toEqual([touche(code, true), touche(code, false)]);
    });

    it("Verr. Maj ne part pas : ce qui est tapé en tient compte", () => {
      expect(frapper("CapsLock", "CapsLock")).toEqual([]);
      expect(frapper("NumLock", "NumLock")).toEqual([]);
      expect(frapper("KeyA", "A")).toEqual([texte("A")]);
    });

    it("AltGr ne part pas, et ce qu'il compose part en texte, sans Ctrl ni Alt tenus", () => {
      // Windows : AltGr arrive comme Ctrl puis AltGr.
      clavier("keydown", "ControlLeft", "Control", { ctrlKey: true });
      expect(clavier("keydown", "AltRight", "AltGraph").defaultPrevented).toBe(true);
      parti();
      expect(frapper("Digit5", "[", { ctrlKey: true, altKey: true, modifierAltGraph: true })).toEqual([
        touche("ControlLeft", false),
        texte("["),
      ]);
      expect(frapper("KeyE", "€", { ctrlKey: true, altKey: true, modifierAltGraph: true })).toEqual([texte("€")]);
      clavier("keyup", "ControlLeft", "Control");
      expect(parti()).toEqual([]);
      // Mac : Option compose aussi. Maj, elle, reste tenue.
      clavier("keydown", "ShiftLeft", "Shift");
      clavier("keydown", "AltLeft", "Alt", { altKey: true });
      clavier("keydown", "MetaLeft", "Meta");
      parti();
      expect(frapper("KeyO", "œ", { altKey: true })).toEqual([touche("AltLeft", false), touche("MetaLeft", false), texte("œ")]);
      // Alt et une lettre : un raccourci.
      expect(frapper("KeyF", "f", { altKey: true })).toEqual([touche("KeyF", true), touche("KeyF", false)]);
    });

    it("un caractère en texte se répète avec la touche", () => {
      clavier("keydown", "Digit2", "é");
      clavier("keydown", "Digit2", "é", { repeat: true });
      expect(parti()).toEqual([texte("é"), texte("é")]);
      // Un seul caractère, même s'il compte pour deux.
      expect(frapper("KeyX", "\u{1D11E}")).toEqual([texte("\u{1D11E}")]);
    });

    it("le pavé numérique suit Verr. Num", () => {
      expect(frapper("Numpad1", "1")).toEqual([touche("Digit1", true), touche("Digit1", false)]);
      expect(frapper("Numpad1", "End")).toEqual([touche("End", true), touche("End", false)]);
      expect(frapper("NumpadEnter", "Enter")).toEqual([touche("NumpadEnter", true), touche("NumpadEnter", false)]);
      expect(frapper("NumpadAdd", "+")).toEqual([texte("+")]);
    });

    it("un clavier de téléphone ne dit que le nom de la touche", () => {
      expect(frapper("", "Backspace")).toEqual([touche("Backspace", true), touche("Backspace", false)]);
      // Rien à en dire : le champ de texte recevra ce qui est tapé.
      expect(clavier("keydown", "", "Unidentified").defaultPrevented).toBe(false);
      expect(parti()).toEqual([]);
      // Une touche sans nom garde sa place.
      expect(frapper("Lang1", "")).toEqual([touche("Lang1", true), touche("Lang1", false)]);
    });

    it("la perte du focus relâche tout", () => {
      clavier("keydown", "ControlLeft", "Control");
      clavier("keydown", "KeyC", "c", { ctrlKey: true });
      parti();
      champ.dispatchEvent(new FocusEvent("blur"));
      expect(parti()).toEqual([touche("ControlLeft", false), touche("KeyC", false)]);
      clavier("keyup", "KeyC", "c");
      expect(parti()).toEqual([]);
    });

    it("relâcher Cmd relâche tout : macOS tait le reste", () => {
      clavier("keydown", "MetaLeft", "Meta");
      clavier("keydown", "KeyC", "c", { metaKey: true });
      parti();
      clavier("keyup", "MetaLeft", "Meta");
      expect(parti()).toEqual([touche("MetaLeft", false), touche("KeyC", false)]);
      clavier("keydown", "KeyC", "c");
      clavier("keydown", "KeyD", "d");
      parti();
      clavier("keyup", "KeyC", "c");
      expect(parti()).toEqual([touche("KeyC", false)]);
    });

    it("la touche de sortie appartient à l'appelant, et relâche tout", () => {
      clavier("keydown", "ControlLeft", "Control");
      parti();
      sortie = (e) => e.code === "Escape" && e.ctrlKey;
      expect(clavier("keydown", "Escape", "Escape", { ctrlKey: true }).defaultPrevented).toBe(false);
      expect(parti()).toEqual([touche("ControlLeft", false)]);
      expect(frapper("Escape", "Escape")).toEqual([touche("Escape", true), touche("Escape", false)]);
    });

    it("sans touche de sortie, tout part", () => {
      main.detacher();
      main = creerMain({ toile, clavier: champ, envoyer: (d) => void parties.push(d) });
      main.attacher();
      expect(frapper("Escape", "Escape")).toHaveLength(2);
    });
  });

  describe("composition et champ de texte", () => {
    const saisir = (inputType: string, data: string | null = null, plus: InputEventInit = {}) => {
      champ.value = "reste";
      champ.dispatchEvent(new InputEvent("input", { inputType, data, ...plus }));
      return parti();
    };

    it("laisse le navigateur composer, puis envoie le texte", () => {
      expect(clavier("keydown", "BracketLeft", "Dead").defaultPrevented).toBe(false);
      expect(clavier("keydown", "KeyE", "ê", { isComposing: true }).defaultPrevented).toBe(false);
      expect(clavier("keydown", "KeyN", "Process").defaultPrevented).toBe(false);
      expect(clavier("keydown", "KeyN", "n", { keyCode: 229 }).defaultPrevented).toBe(false);
      expect(saisir("insertCompositionText", "ê", { isComposing: true })).toEqual([]);
      // Le champ sert encore à la composition.
      expect(champ.value).toBe("reste");
      champ.dispatchEvent(new CompositionEvent("compositionend", { data: "ê" }));
      expect(parti()).toEqual([texte("ê")]);
      expect(champ.value).toBe("");
      // Firefox et Safari redisent le texte composé après coup.
      expect(saisir("insertCompositionText", "ê")).toEqual([]);
      expect(champ.value).toBe("");
    });

    it("une composition abandonnée n'envoie rien", () => {
      champ.dispatchEvent(new CompositionEvent("compositionend", { data: "" }));
      expect(parti()).toEqual([]);
    });

    it("le clavier d'un téléphone écrit dans le champ", () => {
      expect(saisir("insertText", "a")).toEqual([texte("a")]);
      expect(champ.value).toBe("");
      expect(saisir("insertReplacementText", "mot")).toEqual([texte("mot")]);
      expect(saisir("insertText")).toEqual([]);
      expect(saisir("insertLineBreak")).toEqual([touche("Enter", true), touche("Enter", false)]);
      expect(saisir("deleteContentBackward")).toEqual([touche("Backspace", true), touche("Backspace", false)]);
      expect(saisir("insertFromDrop", "x")).toEqual([]);
    });

    it("la toile elle-même peut tenir le clavier", () => {
      main.detacher();
      main = creerMain({ toile, clavier: toile, envoyer: (d) => void parties.push(d) });
      main.attacher();
      toile.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyA", key: "a" }));
      expect(parti()).toEqual([touche("KeyA", true)]);
      toile.dispatchEvent(new CompositionEvent("compositionend", { data: "é" }));
      expect(parti()).toEqual([texte("é")]);
      expect("value" in toile).toBe(false);
    });
  });

  describe("tactile", () => {
    const doigt = (type: string, x: number, y: number, pointerId = 1) => pointer(type, x, y, { pointerType: "touch", pointerId });
    const clic = (b: string, x: number, y: number) => [souris(x, y), bouton(b, true), bouton(b, false)];

    it("toucher clique là où l'on touche, sans prendre le clavier", () => {
      const focus = vi.spyOn(champ, "focus");
      doigt("pointerdown", 100, 100);
      expect(parti()).toEqual([]);
      // Un doigt tremble.
      doigt("pointermove", 100 + 2 * SEUIL_PX, 100);
      doigt("pointerup", 100, 100);
      expect(parti()).toEqual(clic("gauche", 100, 100));
      vi.advanceTimersByTime(APPUI_LONG_MS);
      expect(parti()).toEqual([]);
      expect(focus).not.toHaveBeenCalled();
    });

    it("glisser déplace le pointeur, sans clic", () => {
      doigt("pointerdown", 100, 100);
      doigt("pointermove", 101 + 2 * SEUIL_PX, 100);
      doigt("pointermove", 200, 150);
      image();
      expect(parti()).toEqual([souris(200, 150)]);
      // Revenir au départ ne fait pas un clic.
      doigt("pointermove", 100, 100);
      image();
      expect(parti()).toEqual([souris(100, 100)]);
      vi.advanceTimersByTime(APPUI_LONG_MS);
      doigt("pointerup", 100, 100);
      expect(parti()).toEqual([]);
    });

    it("un glissement en diagonale se mesure en ligne droite", () => {
      doigt("pointerdown", 100, 100);
      doigt("pointermove", 100 + 1.6 * SEUIL_PX, 100 + 1.6 * SEUIL_PX);
      image();
      expect(parti()).toHaveLength(1);
      doigt("pointerup", 100, 100);
      expect(parti()).toEqual([]);
    });

    it("toucher longtemps fait un clic droit, puis plus rien", () => {
      doigt("pointerdown", 100, 100);
      vi.advanceTimersByTime(APPUI_LONG_MS - 1);
      expect(parti()).toEqual([]);
      vi.advanceTimersByTime(1);
      expect(parti()).toEqual(clic("droit", 100, 100));
      doigt("pointermove", 300, 300);
      image();
      doigt("pointerup", 300, 300);
      expect(parti()).toEqual([]);
      // Le toucher suivant repart de zéro.
      doigt("pointerdown", 10, 10);
      doigt("pointerup", 10, 10);
      expect(parti()).toEqual(clic("gauche", 10, 10));
    });

    it("deux doigts font défiler ce qui est sous eux, comme la page suit le doigt", () => {
      doigt("pointerdown", 100, 100, 1);
      doigt("pointerdown", 300, 200, 2);
      expect(parti()).toEqual([]);
      image();
      expect(parti()).toEqual([souris(200, 150)]);
      // Un doigt monte de 100 points : le milieu, de 50, soit un cran vers le bas.
      doigt("pointermove", 100, 0, 1);
      image();
      expect(parti()).toEqual([{ t: "molette", dx: 0, dy: 1 }]);
      doigt("pointermove", 200, 0, 1);
      doigt("pointermove", 400, 200, 2);
      image();
      expect(parti()).toEqual([{ t: "molette", dx: -2, dy: 0 }]);
      // Un doigt se lève : l'autre ne fait plus rien, pas même un clic.
      doigt("pointerup", 200, 0, 1);
      doigt("pointermove", 500, 400, 2);
      image();
      vi.advanceTimersByTime(APPUI_LONG_MS);
      doigt("pointerup", 500, 400, 2);
      expect(parti()).toEqual([]);
      doigt("pointerdown", 10, 10, 3);
      doigt("pointerup", 10, 10, 3);
      expect(parti()).toEqual(clic("gauche", 10, 10));
    });

    it("deux doigts immobiles ne font pas un clic droit", () => {
      doigt("pointerdown", 100, 100, 1);
      doigt("pointerdown", 300, 100, 2);
      vi.advanceTimersByTime(APPUI_LONG_MS);
      expect(parti()).toEqual([souris(200, 100)]);
    });

    it("un troisième doigt arrête le défilement", () => {
      doigt("pointerdown", 100, 100, 1);
      doigt("pointerdown", 300, 100, 2);
      doigt("pointerdown", 500, 100, 3);
      image();
      parti();
      doigt("pointermove", 100, 300, 1);
      image();
      expect(parti()).toEqual([]);
    });

    it("un second doigt après un glissement ou un appui long ne fait pas défiler autre chose qu'eux", () => {
      doigt("pointerdown", 100, 100, 1);
      vi.advanceTimersByTime(APPUI_LONG_MS);
      parti();
      doigt("pointerdown", 300, 100, 2);
      doigt("pointermove", 300, 0, 2);
      image();
      expect(parti()).toEqual([souris(200, 100), { t: "molette", dx: 0, dy: 1 }]);
    });

    it("un toucher dans une bande noire, annulé ou inconnu ne clique pas", () => {
      doigt("pointerdown", 100, -20);
      vi.advanceTimersByTime(APPUI_LONG_MS);
      doigt("pointerup", 100, -20);
      expect(parti()).toEqual([]);
      doigt("pointerdown", 100, -20);
      doigt("pointerup", 100, -20);
      expect(parti()).toEqual([]);
      doigt("pointerdown", 100, 100);
      doigt("pointercancel", 100, 100);
      vi.advanceTimersByTime(APPUI_LONG_MS);
      expect(parti()).toEqual([]);
      doigt("pointermove", 200, 200, 7);
      doigt("pointerup", 200, 200, 7);
      image();
      expect(parti()).toEqual([]);
    });

    it("un stylet se sert comme une souris", () => {
      pointer("pointerdown", 10, 10, { pointerType: "pen", buttons: 1 });
      expect(parti()).toEqual([souris(10, 10), bouton("gauche", true)]);
    });
  });
});

// Ce que Binome utilise de noVNC (docs/API.md du paquet), qui n'a pas de types.
declare module "@novnc/novnc" {
  export default class RFB extends EventTarget {
    constructor(cible: HTMLElement, url: string, options?: { shared?: boolean });
    scaleViewport: boolean;
    resizeSession: boolean;
    background: string;
    sendKey(touche: number, code: string | null, enfoncee?: boolean): void;
    focus(): void;
    disconnect(): void;
  }
}

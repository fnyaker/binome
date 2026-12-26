// Petit rendu Markdown sûr : produit un arbre de données, jamais du HTML.
// L'interface le transforme en éléments (aucun `innerHTML`), donc rien à échapper.

export type Inline =
  | { t: "text"; text: string }
  | { t: "b"; children: Inline[] }
  | { t: "i"; children: Inline[] }
  | { t: "code"; text: string }
  | { t: "a"; href: string; children: Inline[] }
  // Dans un document seulement (documentMd.ts) :
  | { t: "s"; children: Inline[] }
  | { t: "img"; src: string; alt: string }
  | { t: "br" };

/** D'autres mises en forme, essayées d'abord : le noeud et la longueur consommée. */
export type Regles = (s: string, i: number) => [Inline, number] | null;

export type Block =
  | { t: "p"; inline: Inline[] }
  | { t: "ul"; items: Inline[][] }
  | { t: "ol"; items: Inline[][] }
  | { t: "code"; lang: string; text: string };

const FENCE_OPEN = /^```(\S*)\s*$/;
const FENCE_CLOSE = /^```\s*$/;
const BULLET = /^\s*[-*]\s+(.*)/;
const NUMBERED = /^\s*\d+[.)]\s+(.*)/;

export function parseMarkdown(src: string): Block[] {
  const lines = src.split(/\r?\n/);
  const out: Block[] = [];
  let i = 0;
  const startsBlock = (l: string) => FENCE_OPEN.test(l) || BULLET.test(l) || NUMBERED.test(l);
  while (i < lines.length) {
    const line = lines[i];
    const fence = FENCE_OPEN.exec(line);
    if (fence) {
      const body: string[] = [];
      for (i++; i < lines.length && !FENCE_CLOSE.test(lines[i]); i++) body.push(lines[i]);
      i++; // la clôture (absente tant que la réponse est en cours)
      out.push({ t: "code", lang: fence[1], text: body.join("\n") });
      continue;
    }
    const kind = BULLET.test(line) ? ("ul" as const) : NUMBERED.test(line) ? ("ol" as const) : null;
    if (kind) {
      const re = kind === "ul" ? BULLET : NUMBERED;
      const items: Inline[][] = [];
      // Stryker disable next-line EqualityOperator: `lines[longueur]` vaut undefined, qui n'est pas une puce.
      while (i < lines.length) {
        const m = re.exec(lines[i]);
        if (!m) break;
        items.push(parseInline(m[1]));
        i++;
      }
      out.push({ t: kind, items });
      continue;
    }
    if (line.trim() === "") {
      i++;
      continue;
    }
    const para: string[] = [];
    for (; i < lines.length && lines[i].trim() !== "" && !startsBlock(lines[i]); i++) para.push(lines[i]);
    out.push({ t: "p", inline: parseInline(para.join("\n")) });
  }
  return out;
}

const CODE = /`([^`\n]+)`/y;
const BOLD = /\*\*(?=\S)([\s\S]+?)\*\*/y;
const ITALIC = /\*(?=[^\s*])([^*]+?)\*/y;
const LINK = /\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)/y;
const URL_NUE = /https?:\/\/[^\s<>]*[^\s<>.,;:!?)\]]/y;

function at(re: RegExp, s: string, i: number): RegExpExecArray | null {
  re.lastIndex = i;
  return re.exec(s);
}

/** Reconnaît une mise en forme à la position `i` : le noeud et la longueur consommée. */
function inlineAt(s: string, i: number, plus?: Regles): [Inline, number] | null {
  const autre = plus?.(s, i);
  if (autre) return autre;
  let m: RegExpExecArray | null;
  if ((m = at(CODE, s, i))) return [{ t: "code", text: m[1] }, m[0].length];
  if ((m = at(BOLD, s, i))) return [{ t: "b", children: parseInline(m[1], plus) }, m[0].length];
  if ((m = at(ITALIC, s, i))) return [{ t: "i", children: parseInline(m[1], plus) }, m[0].length];
  if ((m = at(LINK, s, i))) return [{ t: "a", href: m[2], children: parseInline(m[1], plus) }, m[0].length];
  if ((m = at(URL_NUE, s, i))) return [{ t: "a", href: m[0], children: [{ t: "text", text: m[0] }] }, m[0].length];
  return null;
}

export function parseInline(s: string, plus?: Regles): Inline[] {
  const out: Inline[] = [];
  let buf = "";
  const flush = () => {
    if (buf) out.push({ t: "text", text: buf });
    buf = "";
  };
  let i = 0;
  while (i < s.length) {
    const hit = inlineAt(s, i, plus);
    if (hit?.[0].t === "text") {
      buf += hit[0].text;
      i += hit[1];
    } else if (hit) {
      flush();
      out.push(hit[0]);
      i += hit[1];
    } else {
      buf += s[i++];
    }
  }
  flush();
  return out;
}

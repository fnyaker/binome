// Faux GitHub du test navigateur (docs/code.md § 7) : ses dépôts sont des dépôts
// nus de ce PC, ses demandes vivent en mémoire. `POST /_/<dépôt>/<numéro>`
// (corps JSON) change une demande comme le feraient les autres : tests, avis.
import { execFileSync } from "node:child_process";
import { join } from "node:path";

export function fauxGithub(depots) {
  const demandes = new Map();
  const fils = new Map();
  let suivant = 100;
  const quand = () => new Date().toISOString();

  const repondre = (methode, chemin, q, corps) => {
    if (chemin[0] === "user") return [200, { login: "ada" }];
    if (chemin[0] === "graphql") return [200, graphql(corps)];
    if (chemin[0] === "_") {
      const d = demandes.get(chemin[1])[chemin[2] - 1];
      for (const f of corps.fils ?? []) fils.set(f.id, f), d.fils.push(f);
      delete corps.fils;
      Object.assign(d, corps);
      return [200, {}];
    }
    const [, proprietaire, nom, ...suite] = chemin;
    const nu = join(depots, proprietaire, `${nom}.git`);
    const git = (...args) => execFileSync("git", ["-c", "user.name=GitHub", "-c", "user.email=noreply@exemple.fr", ...args], { cwd: nu, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
    const commit = (ref) => git("rev-parse", ref).trim();
    if (!demandes.has(nom)) demandes.set(nom, []);
    const l = demandes.get(nom);
    const complete = `${proprietaire}/${nom}`;
    const montrer = (d) => {
      if (d.state === "open") Object.assign(d, { tete: commit(d.de), but: commit(d.vers) });
      return {
        number: d.numero,
        node_id: `PR_${d.numero}`,
        title: d.titre,
        body: d.corps,
        user: { login: d.auteur },
        state: d.state,
        draft: d.brouillon,
        merged_at: d.fusionnee ?? null,
        mergeable_state: d.fusion ?? "clean",
        updated_at: d.quand,
        html_url: `https://github.com/${complete}/pull/${d.numero}`,
        additions: 4,
        deletions: 1,
        commits: 1,
        changed_files: git("diff", "--name-only", `${d.but}...${d.tete}`).trim().split("\n").length,
        head: { ref: d.de, sha: d.tete, repo: { full_name: d.ailleurs ? "lou/copie" : complete } },
        base: { ref: d.vers, sha: d.but, repo: { full_name: complete } },
      };
    };
    const [quoi, n, geste] = suite;
    const d = quoi === "pulls" || quoi === "issues" ? l[n - 1] : null;
    if (!quoi) return [200, { default_branch: "main", permissions: { push: true }, delete_branch_on_merge: false }];
    if (quoi === "branches")
      return [200, git("for-each-ref", "--format=%(refname:short)", "refs/heads").trim().split("\n").map((name) => ({ name }))];
    if (quoi === "compare") {
      const [a, b] = n.split("...");
      return [200, { merge_base_commit: { sha: git("merge-base", a, b).trim() } }];
    }
    if (quoi === "contents") {
      try {
        return [200, git("show", `${q.get("ref")}:${suite.slice(1).join("/")}`)];
      } catch {
        return [404, { message: "Not Found" }];
      }
    }
    if (quoi === "commits") {
      const x = l.find((x) => x.tete === n);
      return [200, geste === "status" ? { statuses: [] } : { check_runs: x?.tests ?? [] }];
    }
    if (quoi === "actions") return [200, "2026-12-28T10:00:00.0Z running 2 tests\n2026-12-28T10:00:01.0Z test compter ... FAILED\n2026-12-28T10:00:01.0Z ##[error]Process completed with exit code 101.\n"];
    if (quoi === "git") return git("update-ref", "-d", suite.slice(1).join("/")), [204, ""];
    if (quoi === "pulls" && !n) {
      if (methode === "GET") return [200, l.filter((x) => x.state === (q.get("state") ?? "open")).map(montrer).reverse()];
      const neuve = { numero: l.length + 1, titre: corps.title, corps: corps.body, auteur: "ada", state: "open", brouillon: corps.draft };
      Object.assign(neuve, { de: corps.head, vers: corps.base, quand: quand(), fils: [], mots: [], avis: [], tests: [] });
      l.push(neuve);
      return [201, montrer(neuve)];
    }
    if (!d) return [404, { message: "Not Found" }];
    if (geste === "files") {
      const noms = git("diff", "--name-status", `${d.but}...${d.tete}`).trim().split("\n");
      return [
        200,
        noms.map((x) => {
          const [s, filename] = x.split("\t");
          const patch = git("diff", `${d.but}...${d.tete}`, "--", filename);
          const compte = (signe) => patch.split("\n").filter((y) => y.startsWith(signe) && !y.startsWith(signe.repeat(3))).length;
          return { filename, status: { A: "added", D: "removed" }[s] ?? "modified", additions: compte("+"), deletions: compte("-"), patch };
        }),
      ];
    }
    if (geste === "comments") {
      if (methode === "GET") return [200, d.mots];
      d.mots.push({ user: { login: "ada" }, body: corps.body, created_at: quand() });
      return [201, {}];
    }
    if (geste === "reviews") {
      if (methode === "GET") return [200, d.avis];
      if (corps.event !== "COMMENT" && d.auteur === "ada") return [422, { message: "Unprocessable Entity", errors: ["Can not approve your own pull request"] }];
      const state = { APPROVE: "APPROVED", REQUEST_CHANGES: "CHANGES_REQUESTED", COMMENT: "COMMENTED" }[corps.event];
      d.avis.push({ user: { login: "ada" }, body: corps.body ?? "", state, submitted_at: quand() });
      for (const c of corps.comments) {
        const f = { id: `F${suivant++}`, path: c.path, line: c.line, startLine: c.start_line, diffSide: c.side, isResolved: false };
        f.comments = { nodes: [{ author: { login: "ada" }, body: c.body, createdAt: quand() }] };
        fils.set(f.id, f);
        d.fils.push(f);
      }
      return [200, {}];
    }
    if (geste === "merge") {
      if (corps.sha !== commit(d.de)) return [409, { message: "Head branch was modified. Review and try the merge again." }];
      const arbre = git("merge-tree", "--write-tree", d.vers, d.de).trim();
      const fusion = git("commit-tree", arbre, "-p", commit(d.vers), "-p", corps.sha, "-m", `Merge pull request #${d.numero}`).trim();
      git("update-ref", `refs/heads/${d.vers}`, fusion);
      Object.assign(d, { state: "closed", fusionnee: quand(), quand: quand() });
      return [200, { merged: true }];
    }
    if (methode === "PATCH") d.state = corps.state;
    return [200, montrer(d)];
  };

  const graphql = ({ query, variables: v }) => {
    if (query.startsWith("query")) {
      const nodes = demandes.get(v.n)[v.d - 1].fils;
      return { data: { repository: { pullRequest: { reviewThreads: { pageInfo: { hasNextPage: false }, nodes } } } } };
    }
    if (query.includes("markPullRequestReadyForReview")) for (const l of demandes.values()) for (const d of l) if (`PR_${d.numero}` === v.id) d.brouillon = false;
    const f = fils.get(v.id);
    if (query.includes("ThreadReply")) f.comments.nodes.push({ author: { login: "ada" }, body: v.texte, createdAt: quand() });
    else if (f) f.isResolved = !query.includes("unresolve");
    return { data: {} };
  };

  return async (req, res, reste) => {
    let brut = "";
    for await (const m of req) brut += m;
    const u = new URL(reste, "http://x");
    const chemin = u.pathname.split("/").filter(Boolean).map(decodeURIComponent);
    const permis = chemin[0] === "_" || req.headers.authorization === "Bearer jeton-e2e";
    const [statut, corps] = permis ? repondre(req.method, chemin, u.searchParams, brut ? JSON.parse(brut) : null) : [401, { message: "Bad credentials" }];
    res.statusCode = statut;
    res.end(typeof corps === "string" ? corps : JSON.stringify(corps));
  };
}

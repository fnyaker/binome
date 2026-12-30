// compiler.sh avec de faux outils : ce qu'il demande à Cargo, et ce qu'il refuse.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

const compiler = fileURLToPath(new URL("../compiler.sh", import.meta.url));
const MUSL = "x86_64-unknown-linux-musl";

/** Un exécutable ELF sans rien dedans : il ne demande aucune bibliothèque du système. */
function autonome() {
  const elf = Buffer.alloc(64);
  elf.set([0x7f, 0x45, 0x4c, 0x46, 2, 1, 1]);
  elf.writeUInt16LE(2, 16); // exécutable
  elf.writeUInt16LE(62, 18); // x86_64
  elf.writeUInt32LE(1, 20);
  elf.writeUInt16LE(64, 52);
  return elf;
}

/** Lance compiler.sh pour PhotoCraft ; `programme` est ce que Cargo « compile » pour les agents. */
function compile(programme, faux = {}) {
  const d = mkdtempSync(join(tmpdir(), "compiler-"));
  after(() => rmSync(d, { recursive: true, force: true }));
  const [bin, travail, sortie, journal] = ["bin", "travail", "sortie", "journal"].map((n) => join(d, n));
  const sources = join(travail, "photocraft");
  for (const x of [bin, join(sources, ".git")]) mkdirSync(x, { recursive: true });
  writeFileSync(join(sources, "Cargo.lock"), 'name = "wasm-bindgen"\nversion = "1.2.3"\n');
  for (const f of ["LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"]) writeFileSync(join(sources, f), f);
  writeFileSync(join(d, "programme"), programme);
  const outils = {
    git: "exit 0",
    "wasm-bindgen": 'echo "wasm-bindgen 1.2.3"',
    "musl-gcc": "exit 0",
    uname: "echo x86_64",
    strip: 'cp "$3" "$2"',
    rustup: `echo "rustup $*" >>"${journal}"`,
    cargo: `echo "cargo $*" >>"${journal}"
case "$*" in
  metadata*) echo '{"packages":[],"workspace_members":[]}' ;;
  build*photocraft-cli*)
    for ou in target/release target/${MUSL}/release; do mkdir -p $ou; cp "${join(d, "programme")}" $ou/photocraft-cli; done ;;
esac`,
    ...faux,
  };
  for (const [nom, corps] of Object.entries(outils)) {
    writeFileSync(join(bin, nom), `#!/bin/sh\n${corps}\n`);
    chmodSync(join(bin, nom), 0o755);
  }
  const { status, stderr } = spawnSync(compiler, ["photocraft", travail, sortie], { encoding: "utf8", env: { ...process.env, PATH: `${bin}:${process.env.PATH}` } });
  return { status, stderr, sortie, journal: existsSync(journal) ? readFileSync(journal, "utf8").split("\n") : [] };
}

test("le programme des agents se compile sans dépendre du système où il tournera", () => {
  const { status, stderr, sortie, journal } = compile(autonome());
  assert.equal(status, 0, stderr);
  assert.ok(existsSync(join(sortie, "photocraft-cli-x86_64")));
  assert.ok(journal.includes(`rustup target add ${MUSL}`), journal.join("\n"));
  assert.ok(journal.includes(`cargo build --release --locked --target ${MUSL} -p photocraft-cli --no-default-features`), journal.join("\n"));
  // Ses licences sont celles de ce qui est vraiment compilé, musl compris.
  assert.ok(journal.some((l) => l.startsWith("cargo tree ") && l.includes(`-p photocraft-cli --target ${MUSL} --no-default-features`)), journal.join("\n"));
  assert.match(readFileSync(join(sortie, "licences", "MUSL.txt"), "utf8"), /Rich Felker/);
});

test("un programme lié au système de la machine qui compile est refusé", () => {
  const { status, stderr } = compile(readFileSync("/bin/sh"));
  assert.equal(status, 1);
  assert.match(stderr, /photocraft-cli dépend du système/);
});

test("sans musl-gcc, tout s'arrête avant de compiler", () => {
  const { status, stderr, journal } = compile(autonome(), { "musl-gcc": "exit 1" });
  assert.equal(status, 1);
  assert.match(stderr, /musl-tools/);
  assert.ok(!journal.some((l) => l.startsWith("cargo build")), journal.join("\n"));
});

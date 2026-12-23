import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const target = "x86_64-pc-windows-msvc";
const cargo = (...args) => execFileSync("cargo", [...args, "--locked"], {
  encoding: "utf8", maxBuffer: 16 * 1024 * 1024,
});
const { packages } = JSON.parse(cargo("metadata", "--format-version", "1", "--filter-platform", target));
const tree = cargo("tree", "-p", "autoeq", "--target", target, "--edges", "normal", "--prefix", "none");
const ids = new Set(tree.trim().split(/\r?\n/).map(line => line.split(" ").slice(0, 2).join(" ")));
const id = pkg => `${pkg.name} v${pkg.version}`;
const dependencies = packages.filter(pkg => pkg.source && ids.has(id(pkg)));
if (!dependencies.length || ids.size !== packages.filter(pkg => ids.has(id(pkg))).length) {
  throw new Error("Impossibile identificare tutte le dipendenze nell'albero Cargo");
}
const read = path => readFileSync(path, "utf8").replace(/\r\n/g, "\n").replace(/[ \t]+$/gm, "").trim();

// Some crates declare a standard license but ship no copy of its text.
function sharedText(name, file) {
  const pkg = dependencies.find(pkg => pkg.name === name);
  return read(join(dirname(pkg.manifest_path), file));
}
const apache = sharedText("ahash", "LICENSE-APACHE");
const boost = sharedText("error-code", "LICENSE");
const extra = {
  "aws-lc-sys": ["aws-lc/LICENSE", "aws-lc/third_party/fiat/LICENSE"],
  "regex-syntax": ["src/unicode_tables/LICENSE-UNICODE"],
  "tracing-core": ["src/spin/LICENSE"],
  epaint_default_fonts: ["fonts/Hack-Regular.txt", "fonts/egui-icons.txt",
    "fonts/emoji-icon-font-mit-license.txt", "fonts/OFL.txt", "fonts/UFL.txt"],
};

const texts = new Map();
const index = [];
for (const pkg of dependencies) {
  const dir = dirname(pkg.manifest_path);
  const files = readdirSync(dir).filter(name =>
    /^(licen[cs]e|notice|copyright|copying|unlicense)/i.test(name) && !name.endsWith(".spdx")
  ).sort();
  const notices = new Set();
  if (!pkg.license || !pkg.source.startsWith("registry+https://github.com/rust-lang/crates.io-index")) {
    throw new Error(`Controllare la fonte e la licenza di ${id(pkg)}`);
  }
  if (!files.length) {
    if (["Apache-2.0", "MIT OR Apache-2.0"].includes(pkg.license) ||
        (pkg.name === "epaint_default_fonts" && pkg.license === "(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0")) {
      notices.add(apache);
    }
    else if (pkg.license === "BSL-1.0") notices.add(boost);
    else throw new Error(`Testo della licenza mancante per ${id(pkg)}`);
  }
  for (const file of [...files, ...(extra[pkg.name] ?? [])]) {
    // self_cell offers a choice. Use the Apache-2.0 alternative.
    if (pkg.name === "self_cell" && pkg.license === "Apache-2.0 OR GPL-2.0-only" && file === "LICENSE-GPLv2") continue;
    notices.add(read(join(dir, file)));
  }
  if (pkg.name === "epaint_default_fonts") {
    notices.add("NotoEmoji-Regular.ttf — Copyright 2013 Google Inc. All Rights Reserved. (OFL.txt)\n" +
      "Ubuntu-Light.ttf — Copyright 2011 Canonical Ltd. Licensed under the Ubuntu Font Licence 1.0 (UFL.txt)");
  }
  const refs = [];
  for (const notice of notices) {
    if (!texts.has(notice)) texts.set(notice, texts.size + 1);
    refs.push(`[${texts.get(notice)}]`);
  }
  index.push(`${id(pkg)} — ${pkg.license}  ${refs.join(" ")}`);
  if (pkg.license.includes("MPL-2.0")) {
    index.push(`  Sorgenti MPL 2.0 — https://crates.io/api/v1/crates/${pkg.name}/${pkg.version}/download`);
  }
}

const output = [
  "Rickroll AutoEQ · Projecto-mixer — codice originale", read("LICENSE"),
  `Dipendenze Cargo di Rickroll AutoEQ per ${target} (cargo tree --edges normal, Cargo.lock)\n` +
  "Le espressioni di licenza sono quelle dichiarate nei pacchetti. Le parentesi quadre\n" +
  "rimandano ai testi e ai crediti riportati di seguito. Per self_cell si usa Apache-2.0.\n" +
  "Per il catalogo musicale vedi LEGGIMI.txt.",
  index.join("\n"),
  ...Array.from(texts, ([text, ref]) => `========== [${ref}] ==========\n\n${text}`),
];
writeFileSync("winbuild/LICENZE.txt", output.join("\n\n") + "\n");
console.log(`${dependencies.length} dipendenze, ${texts.size} testi e attribuzioni`);

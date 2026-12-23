import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, createReadStream, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL("../", import.meta.url)));
const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
if (!/^host: x86_64-pc-windows-msvc$/m.test(host)) {
  throw new Error("Use Rust stable for Windows x64 MSVC.");
}
const { packages, target_directory } = JSON.parse(execFileSync("cargo",
  ["metadata", "--locked", "--format-version", "1", "--no-deps"], { encoding: "utf8" }));
const version = packages.find(p => p.name === "autoeq").version;
const tag = process.argv[2];
if (tag && tag !== "v" + version) throw new Error("Expected tag v" + version);
if (statSync("winbuild/data/catalog.sqlite").size < 4096) {
  throw new Error("Missing offline catalog. Run git lfs pull.");
}

execFileSync("cargo", ["build", "--release", "--locked", "-p", "autoeq"], { stdio: "inherit" });
await import("./windows-licenses.mjs");
process.chdir("winbuild");
copyFileSync(join(target_directory, "release", "autoeq.exe"), "Rickroll-AutoEQ.exe");
const zip = "Rickroll-AutoEQ-v" + version + "-windows-x64.zip";
const tar = join(process.env.SystemRoot, "System32", "tar.exe");
const files = ["Rickroll-AutoEQ.exe", "LEGGIMI.txt", "LICENZE.txt", "data/catalog.sqlite"];
execFileSync(tar, ["-a", "-cf", zip, ...files], { stdio: "inherit" });

const hashes = [];
for (const name of [zip, "Rickroll-AutoEQ.exe"]) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(name)) hash.update(chunk);
  hashes.push(hash.digest("hex") + "  " + name);
}
writeFileSync(zip + ".sha256", hashes.join("\n") + "\n");
console.log(hashes.join("\n"));

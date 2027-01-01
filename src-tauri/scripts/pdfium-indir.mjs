// PDF okuyucunun kullandığı pdfium kütüphanesini src-tauri/pdfium/ içine indirir.
// Kullanım: node src-tauri/scripts/pdfium-indir.mjs
//
// Sürüm sabittir ve dosyanın sağlama toplamı doğrulanır. Sürüm değişince
// Cargo.toml içindeki `pdfium_XXXX` özelliği de aynı numaraya çekilmelidir.
// Toplamlar: https://github.com/bblanchon/pdfium-binaries/releases

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SURUM = "8179";

// macOS paketi hem Intel hem Apple Silicon içerir.
const PAKETLER = {
  "darwin-arm64": ["mac-univ", "7512d05e5efdb977f00148b9325ebd788ec936a84751cb945c7135c6a2525383"],
  "darwin-x64": ["mac-univ", "7512d05e5efdb977f00148b9325ebd788ec936a84751cb945c7135c6a2525383"],
  "linux-arm64": ["linux-arm64", "18bb6d568257b28d14f6c3b8bfb48caf73d4615b319ca4d43b424c2a03431d9f"],
  "linux-x64": ["linux-x64", "b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b"],
  "win32-arm64": ["win-arm64", "9c659bf0cd9bdefcbf7ec0e4b1675c2961e0fdfd4ce097b411efd9742832fe06"],
  "win32-x64": ["win-x64", "836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6"],
};
const KUTUPHANELER = {
  darwin: "lib/libpdfium.dylib",
  linux: "lib/libpdfium.so",
  win32: "bin/pdfium.dll",
};

const paket = PAKETLER[`${process.platform}-${process.arch}`];
if (!paket) {
  throw new Error(`Bu platform için pdfium tanımlı değil: ${process.platform}-${process.arch}`);
}
const [ad, beklenen] = paket;
const kutuphane = KUTUPHANELER[process.platform];

const srcTauri = dirname(dirname(fileURLToPath(import.meta.url)));
const hedef = join(srcTauri, "pdfium");
const damga = join(hedef, "SHA256"); // inen paketin toplamı; aynıysa yeniden indirilmez

if (existsSync(damga) && readFileSync(damga, "utf8").trim() === beklenen) {
  console.log(`pdfium ${SURUM} zaten hazır.`);
  process.exit(0);
}

const adres = `https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${SURUM}/pdfium-${ad}.tgz`;
console.log(`pdfium indiriliyor: ${adres}`);
const yanit = await fetch(adres);
if (!yanit.ok) throw new Error(`İndirilemedi: HTTP ${yanit.status}`);
const veri = Buffer.from(await yanit.arrayBuffer());

const toplam = createHash("sha256").update(veri).digest("hex");
if (toplam !== beklenen) {
  throw new Error(`Sağlama toplamı tutmuyor.\n  beklenen: ${beklenen}\n  gelen:    ${toplam}`);
}

const gecici = mkdtempSync(join(srcTauri, ".pdfium-"));
try {
  writeFileSync(join(gecici, "paket.tgz"), veri);
  // tar üç platformda da hazır gelir. Göreli ad kullanılır; bazı tar sürümleri "C:\" yolunu sunucu adı sanır.
  execFileSync("tar", ["-xzf", "paket.tgz"], { cwd: gecici, stdio: "inherit" });

  rmSync(hedef, { recursive: true, force: true });
  mkdirSync(hedef);
  cpSync(join(gecici, kutuphane), join(hedef, kutuphane.split("/")[1]));
  // Lisans metinleri programla birlikte dağıtılmak zorunda.
  cpSync(join(gecici, "LICENSE"), join(hedef, "LICENSE"));
  cpSync(join(gecici, "licenses"), join(hedef, "licenses"), { recursive: true });
  writeFileSync(damga, `${beklenen}\n`); // en sonda: yarım kalan kurulum hazır sayılmasın
} finally {
  rmSync(gecici, { recursive: true, force: true });
}
console.log(`pdfium ${SURUM} hazır: src-tauri/pdfium/`);

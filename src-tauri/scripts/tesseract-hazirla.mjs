// Taranmış sayfaları okuyan Tesseract programını kaynaktan derler ve Türkçe dil
// verisiyle birlikte src-tauri/tesseract/ içine koyar.
// Kullanım: node src-tauri/scripts/tesseract-hazirla.mjs
//
// Neden hazır ikili indirilmiyor: Tesseract projesi yalnızca Windows kurucusu yayımlar;
// macOS ve Linux için güvenilir, kendi başına çalışan bir ikili yok. Kaynaktan derleyince
// üç platformda aynı sürüm, aynı ayarlar ve hiçbir ek kütüphane gerekmeyen tek dosya çıkar.
//
// İndirilen her dosyanın sürümü sabittir ve sağlama toplamı doğrulanır.
// Gerekenler: C++ derleyicisi (Rust zaten ister) ve cmake; cmake yoksa geçici indirilir.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const LEPTONICA = {
  adres: "https://github.com/DanBloomberg/leptonica/releases/download/1.87.0/leptonica-1.87.0.tar.gz",
  toplam: "c73363397f96eb1295602bf44d708a994ad42046c791bf03ea0505d829bdb6a7",
  klasor: "leptonica-1.87.0",
};
const TESSERACT = {
  adres: "https://github.com/tesseract-ocr/tesseract/archive/refs/tags/5.5.7.tar.gz",
  toplam: "0894a9a2082a6053a765843bf99802536e3640c8cc859711ae5d4c51bc0b821e",
  klasor: "tesseract-5.5.7",
};
const MODEL = {
  adres:
    "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/88169441a5a6de8aa40939d709b3db1ab4270774/tur.traineddata",
  toplam: "7393381111e1152420fc4092cb44eef4237580d21b92bf30d7d221aad192c6b7",
};
const CMAKE_ADRES = "https://github.com/Kitware/CMake/releases/download/v4.5.2/cmake-4.5.2-";
const CMAKELER = {
  darwin: ["macos-universal.tar.gz", "55d0cc30ab949dfa074a84cce5b90b45554ed035e032cd6470bc8dae09e86778", "CMake.app/Contents/bin/cmake"],
  linux: ["linux-x86_64.tar.gz", "0a00a79ae6bf9f829d9b88a9b1a770db7a5d6fc188cc18cdec698916ec9c257a", "bin/cmake"],
  win32: ["windows-x86_64.zip", "146cb18047db605762c0ac1297fc52236d6d03ac0b866a40bbd680534d96d01d", "bin/cmake.exe"],
};

const betik = fileURLToPath(import.meta.url);
const srcTauri = dirname(dirname(betik));
const hedef = join(srcTauri, "tesseract");
const damga = join(hedef, "DAMGA");
// Betik değişince (sürüm, ayar) yeniden derlensin.
const beklenen = createHash("sha256")
  .update(readFileSync(betik, "utf8").replaceAll("\r\n", "\n"))
  .update(`${process.platform}-${process.arch}`)
  .digest("hex");

if (existsSync(damga) && readFileSync(damga, "utf8").trim() === beklenen) {
  console.log("Tesseract zaten hazır.");
  process.exit(0);
}

const gecici = mkdtempSync(join(srcTauri, ".tesseract-"));
const calistir = (komut, ...secenekler) => execFileSync(komut, secenekler, { cwd: gecici, stdio: "inherit" });

async function indir({ adres, toplam }, ad) {
  console.log(`İndiriliyor: ${adres}`);
  const yanit = await fetch(adres);
  if (!yanit.ok) throw new Error(`İndirilemedi: HTTP ${yanit.status}`);
  const veri = Buffer.from(await yanit.arrayBuffer());
  const gelen = createHash("sha256").update(veri).digest("hex");
  if (gelen !== toplam) {
    throw new Error(`Sağlama toplamı tutmuyor: ${adres}\n  beklenen: ${toplam}\n  gelen:    ${gelen}`);
  }
  writeFileSync(join(gecici, ad), veri);
}

async function cmakeBul() {
  try {
    execFileSync("cmake", ["--version"], { stdio: "ignore" });
    return "cmake";
  } catch {
    // Kurulu değil; yalnızca bu derleme için indirilir, sonra silinir.
  }
  const cmake = CMAKELER[process.platform];
  if (!cmake || (process.platform !== "darwin" && process.arch !== "x64")) throw new Error("cmake gerekli.");
  const [ad, toplam, yol] = cmake;
  await indir({ adres: CMAKE_ADRES + ad, toplam }, ad);
  calistir("tar", "-xf", ad);
  return join(gecici, `cmake-4.5.2-${ad.replace(/\.(tar\.gz|zip)$/, "")}`, yol);
}

// Windows'ta program dosya yollarını UTF-8 olarak işlesin (Windows 10 1903 ve sonrası).
// Yoksa Tesseract, dil verisini "C:\\Users\\Şule" gibi bir klasörde bulamayabilir.
const UTF8_BILDIRIMI = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly manifestVersion="1.0" xmlns="urn:schemas-microsoft-com:asm.v1">
  <application>
    <windowsSettings>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
</assembly>
`;

// Tek mimari için derler ve çıkan programın yolunu döner.
function derle(cmake, mimari) {
  const kur = join(gecici, `kur-${mimari}`);
  const ortak = [
    "-DCMAKE_BUILD_TYPE=Release",
    "-DBUILD_SHARED_LIBS=OFF",
    "-DSW_BUILD=OFF", // Windows'ta varsayılan olan ek paket yöneticisi istenmez
    `-DCMAKE_INSTALL_PREFIX=${kur}`,
    `-DCMAKE_PREFIX_PATH=${kur}`,
  ];
  if (process.platform === "darwin") {
    ortak.push(
      `-DCMAKE_OSX_ARCHITECTURES=${mimari}`,
      `-DCMAKE_SYSTEM_PROCESSOR=${mimari}`,
      "-DCMAKE_SYSTEM_NAME=Darwin", // yoksa cmake işlemciyi bu bilgisayarınkiyle değiştirir
      // Çapraz derlemede deneme programı çalıştırılamaz; yanıtı elle verilir: TIFF yok.
      "-DLEPT_TIFF_RESULT=1",
      "-DCMAKE_OSX_DEPLOYMENT_TARGET=13.0", // tauri.conf.json ile aynı
    );
  } else if (process.platform === "win32") {
    // C++ çalışma kütüphanesi programın içine girer; kullanıcıdan kurulum istenmez.
    ortak.push("-DCMAKE_POLICY_DEFAULT_CMP0091=NEW", "-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded");
    // cmake ters eğik çizgiyi kaçış işareti sayar.
    const bildirim = join(gecici, "utf8.manifest").replaceAll("\\", "/");
    writeFileSync(bildirim, UTF8_BILDIRIMI);
    ortak.push(`-DCMAKE_EXE_LINKER_FLAGS=/MANIFEST:EMBED /MANIFESTINPUT:"${bildirim}"`);
  } else {
    ortak.push("-DCMAKE_EXE_LINKER_FLAGS=-static-libstdc++ -static-libgcc");
  }
  const adim = (kaynak, ...secenekler) => {
    const insa = join(gecici, `insa-${kaynak}-${mimari}`);
    calistir(cmake, "-S", kaynak, "-B", insa, ...ortak, ...secenekler);
    calistir(cmake, "--build", insa, "--config", "Release", "--parallel", String(availableParallelism()));
    calistir(cmake, "--install", insa, "--config", "Release");
  };
  // Görüntüyü biz sıkıştırılmamış (PGM) veririz; resim biçimi kütüphaneleri gerekmez.
  // Az kod, az saldırı yüzeyi.
  const bicimler = ["ZLIB", "PNG", "GIF", "JPEG", "TIFF", "WEBP", "OPENJPEG"];
  adim(LEPTONICA.klasor, ...bicimler.map((ad) => `-DENABLE_${ad}=OFF`));
  adim(
    TESSERACT.klasor,
    "-DBUILD_TRAINING_TOOLS=OFF",
    "-DGRAPHICS_DISABLED=ON",
    "-DDISABLED_LEGACY_ENGINE=ON", // Türkçe modelde yalnızca yeni (LSTM) motor var
    "-DDISABLE_TIFF=ON",
    "-DDISABLE_ARCHIVE=ON",
    "-DDISABLE_CURL=ON", // adresten resim indirme özelliği de böylece yoktur
    "-DINSTALL_CONFIGS=OFF",
    "-DENABLE_CCACHE=OFF",
    "-DWIN32_MT_BUILD=ON",
  );
  return join(kur, "bin", process.platform === "win32" ? "tesseract.exe" : "tesseract");
}

try {
  await indir(LEPTONICA, "leptonica.tar.gz");
  await indir(TESSERACT, "tesseract.tar.gz");
  await indir(MODEL, "tur.traineddata");
  // Göreli ad kullanılır; bazı tar sürümleri "C:\" yolunu sunucu adı sanır.
  calistir("tar", "-xzf", "leptonica.tar.gz");
  calistir("tar", "-xzf", "tesseract.tar.gz");
  const cmake = await cmakeBul();

  rmSync(hedef, { recursive: true, force: true });
  mkdirSync(hedef);
  const program = join(hedef, process.platform === "win32" ? "tesseract.exe" : "tesseract");
  if (process.platform === "darwin") {
    // macOS paketi hem Intel hem Apple Silicon içerir.
    const ikisi = ["arm64", "x86_64"].map((mimari) => derle(cmake, mimari));
    calistir("lipo", "-create", ...ikisi, "-output", program);
    calistir("strip", "-x", program);
    calistir("codesign", "--force", "--sign", "-", program); // strip imzayı bozar
  } else {
    cpSync(derle(cmake, process.arch), program);
    if (process.platform === "linux") calistir("strip", program);
  }
  if (process.platform !== "win32") chmodSync(program, 0o755);
  cpSync(join(gecici, "tur.traineddata"), join(hedef, "tur.traineddata"));
  // Lisans metinleri programla birlikte dağıtılmak zorunda. Dil verisinin lisansı
  // Tesseract ile aynıdır (Apache 2.0).
  cpSync(join(gecici, TESSERACT.klasor, "LICENSE"), join(hedef, "LICENSE-tesseract.txt"));
  cpSync(join(gecici, LEPTONICA.klasor, "leptonica-license.txt"), join(hedef, "LICENSE-leptonica.txt"));
  writeFileSync(damga, `${beklenen}\n`); // en sonda: yarım kalan kurulum hazır sayılmasın
} finally {
  rmSync(gecici, { recursive: true, force: true });
}
console.log("Tesseract hazır: src-tauri/tesseract/");

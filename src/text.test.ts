import { describe, expect, it } from "vitest";
import type { Place, PreviewSnippet } from "./api";
import {
  addChoice,
  copiedMessage,
  dayLabel,
  folderLabel,
  folderName,
  hasParagraph,
  moveSelection,
  percentOf,
  placeLabel,
  quoteText,
  scanMessage,
  splitHighlights,
  unsupportedMessage,
  updateMessage,
} from "./text";

const join = (text: string, ranges: [number, number][]) =>
  splitHighlights(text, ranges.map(([start, end]) => ({ start, end })))
    .map((s) => (s.hit ? `[${s.text}]` : s.text))
    .join("");

describe("splitHighlights", () => {
  it("aralıkları vurgulu parçalara böler", () => {
    expect(join("kira alacağı ve kira", [[0, 4], [16, 20]])).toBe("[kira] alacağı ve [kira]");
  });
  it("aralık yoksa metni tek parça verir", () => {
    expect(splitHighlights("metin", [])).toEqual([{ text: "metin", hit: false }]);
  });
  it("sırasız, çakışan ve taşan aralıklarda metni bozmaz", () => {
    expect(join("abcdef", [[4, 99], [0, 3], [1, 2], [2, 4]])).toBe("[abc][d][ef]");
    expect(join("abc", [[5, 9], [2, 1]])).toBe("abc");
  });
  it("UTF-16 konumlarını kullanır", () => {
    expect(join("📄 İcra", [[3, 7]])).toBe("📄 [İcra]");
  });
});

describe("folderLabel", () => {
  it("kullanıcı klasörünü atar", () => {
    expect(folderLabel("/home/ornek/Belgeler/Sözleşmeler/a.docx")).toBe("Belgeler / Sözleşmeler");
    expect(folderLabel("C:\\Users\\ornek\\Desktop\\a.pdf")).toBe("Desktop");
  });
  it("kullanıcı klasörü dışındaki yolu olduğu gibi verir", () => {
    expect(folderLabel("D:\\Arşiv\\2026\\a.udf")).toBe("D: / Arşiv / 2026");
  });
});

describe("placeLabel", () => {
  it("numaralı yerleri yazar", () => {
    expect(placeLabel({ kind: "page", number: 3 })).toBe("Sayfa 3");
    expect(placeLabel({ kind: "paragraph", number: 9 })).toBe("Paragraf 9");
    expect(placeLabel({ kind: "slide", number: 4 })).toBe("Slayt 4");
    expect(placeLabel({ kind: "slideNotes", number: 4 })).toBe("Slayt 4, notlar");
  });
  it("tablo satırında varsa sayfa adını da yazar", () => {
    expect(placeLabel({ kind: "row", sheet: "Sayfa1", number: 42 })).toBe("Sayfa1, satır 42");
    expect(placeLabel({ kind: "row", sheet: null, number: 42 })).toBe("Satır 42");
  });
  it("bölümün adını yazar, yer yoksa boş kalır", () => {
    expect(placeLabel({ kind: "section", name: "Ek" })).toBe("Ek");
    expect(placeLabel({ kind: "none" })).toBe("");
  });
});

describe("quoteText", () => {
  const snippet = (over: Partial<PreviewSnippet>): PreviewSnippet => ({
    text: "…zamanaşımına uğramıştır.",
    highlights: [],
    place: { kind: "none" },
    scanned: false,
    sentence: "Talep zamanaşımına uğramıştır.",
    paragraphText: null,
    ...over,
  });
  const sentence = (name: string, place: Place) => quoteText(snippet({ place }), "sentence", name);

  it("ekrandaki kısa metni değil tam cümleyi, kaynağıyla tek satırda yazar", () => {
    expect(sentence("Cevap dilekçesi.pdf", { kind: "page", number: 2 })).toBe(
      "“Talep zamanaşımına uğramıştır.” (Cevap dilekçesi.pdf, s. 2)",
    );
  });
  it("paragrafı yazar; paragraf yoksa cümleye döner", () => {
    const place: Place = { kind: "paragraph", number: 9 };
    const paragraphText = "Talep zamanaşımına uğramıştır. Reddi gerekir.";
    expect(quoteText(snippet({ place, paragraphText }), "paragraph", "Zabıt.udf")).toBe(
      "“Talep zamanaşımına uğramıştır. Reddi gerekir.” (Zabıt.udf)",
    );
    expect(quoteText(snippet({ place }), "paragraph", "Zabıt.udf")).toBe(sentence("Zabıt.udf", place));
  });
  it("yeri belge türüne göre yazar, paragraf numarasını yazmaz", () => {
    const source = (name: string, place: Place) => sentence(name, place).split("” ")[1];
    expect(source("Zabıt.udf", { kind: "paragraph", number: 9 })).toBe("(Zabıt.udf)");
    expect(source("Sunum.pptx", { kind: "slide", number: 4 })).toBe("(Sunum.pptx, slayt 4)");
    expect(source("Sunum.pptx", { kind: "slideNotes", number: 4 })).toBe("(Sunum.pptx, slayt 4, notlar)");
    expect(source("Liste.xlsx", { kind: "row", sheet: "Sayfa1", number: 42 })).toBe("(Liste.xlsx, Sayfa1, satır 42)");
    expect(source("Liste.csv", { kind: "row", sheet: null, number: 42 })).toBe("(Liste.csv, satır 42)");
    expect(source("Not.docx", { kind: "section", name: "Ek" })).toBe("(Not.docx, Ek)");
    expect(source("Not.docx", { kind: "none" })).toBe("(Not.docx)");
  });
  it("boşlukları teke indirir, iç tırnaklara dokunmaz", () => {
    expect(quoteText(snippet({ sentence: " Tanık\n\t“görmedim”  dedi. " }), "sentence", "Zabıt.udf")).toBe(
      "“Tanık “görmedim” dedi.” (Zabıt.udf)",
    );
  });
  it("taramadan okunan belgede aynı biçimi yazar; uyarı yalnızca onaydadır", () => {
    const place: Place = { kind: "page", number: 1 };
    expect(quoteText(snippet({ place, scanned: true }), "sentence", "Tutanak.pdf")).toBe(
      "“Talep zamanaşımına uğramıştır.” (Tutanak.pdf, s. 1)",
    );
    expect(copiedMessage("sentence", true)).toBe("Cümle kopyalandı. Taramadan okundu, aslıyla karşılaştırın");
    expect(copiedMessage("paragraph", false)).toBe("Paragraf kopyalandı");
  });
  it("paragraf düğmesi yalnızca paragraf cümleden farklıysa vardır", () => {
    expect(hasParagraph(snippet({}))).toBe(false);
    expect(hasParagraph(snippet({ paragraphText: "Talep zamanaşımına uğramıştır." }))).toBe(false);
    expect(hasParagraph(snippet({ paragraphText: "Talep zamanaşımına uğramıştır. Reddi gerekir." }))).toBe(true);
  });
});

describe("moveSelection", () => {
  it("listenin uçlarında durur", () => {
    expect(moveSelection(0, -1, 3)).toBe(0);
    expect(moveSelection(1, 1, 3)).toBe(2);
    expect(moveSelection(2, 1, 3)).toBe(2);
  });
});

describe("tarama ilerlemesi", () => {
  const status = { state: "scanning" as const, done: 38, total: 100, unreadable: 0 };
  it("yüzdeyi 0-100 arasında verir", () => {
    expect(percentOf(1, 3)).toBe(33);
    expect(percentOf(5, 4)).toBe(100);
    expect(percentOf(0, 0)).toBeNull();
  });
  it("duruma göre yazar", () => {
    expect(scanMessage(status)).toBe("%38 hazır.");
    expect(scanMessage({ ...status, total: 0 })).toBe("Dosyalar sayılıyor…");
    expect(scanMessage({ ...status, state: "idle" })).toBe("Tarama bitti.");
  });
});

describe("klasörler", () => {
  const known = [{ name: "Masaüstü", path: "C:\\Users\\ornek\\Desktop\\" }];
  it("varsayılan klasörü Türkçe adıyla yazar", () => {
    expect(folderName("C:\\Users\\ornek\\Desktop", known)).toBe("Masaüstü");
    expect(folderName("/home/ornek/Arşiv", known)).toBe("Arşiv");
    expect(folderName("/", known)).toBe("/");
  });
  it("aynı klasörü iki kez eklemez", () => {
    const once = addChoice([], "/home/ornek/Arşiv");
    expect(once).toEqual([{ path: "/home/ornek/Arşiv", name: "Arşiv", on: true }]);
    expect(addChoice([{ ...once[0], on: false }], "/home/ornek/Arşiv")).toEqual(once);
  });
});

describe("updateMessage", () => {
  it("sürüm numarasını ve indirme yüzdesini yazar", () => {
    expect(updateMessage({ step: "available", version: "0.2.0" })).toBe("Yeni sürüm hazır: 0.2.0");
    expect(updateMessage({ step: "downloading", percent: 40 })).toContain("(%40)");
    expect(updateMessage({ step: "downloading", percent: null })).not.toContain("%");
  });
});

describe("dayLabel", () => {
  const now = new Date(2027, 0, 2, 10).getTime();
  const at = (...args: [number, number, number, number]) => dayLabel(new Date(...args).getTime(), now);
  it("yakın günleri adıyla, ötekileri tarihle yazar", () => {
    expect(at(2027, 0, 2, 0)).toBe("bugün");
    expect(at(2027, 0, 1, 23)).toBe("dün");
    expect(at(2026, 11, 18, 9)).toBe("18 Aralık 2026");
  });
});

describe("unsupportedMessage", () => {
  it("türleri ve sayıları tek cümlede sayar", () => {
    expect(unsupportedMessage([{ extension: "doc", count: 1 }])).toBe(
      "Bu klasörlerde 1 .doc dosyası var; bunlar henüz aranmıyor.",
    );
    const counts = [
      { extension: "doc", count: 1340 },
      { extension: "xlsx", count: 120 },
      { extension: "msg", count: 45 },
    ];
    expect(unsupportedMessage(counts)).toBe(
      "Bu klasörlerde 1.340 .doc, 120 .xlsx ve 45 .msg dosyası var; bunlar henüz aranmıyor.",
    );
  });
});

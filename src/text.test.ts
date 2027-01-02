import { describe, expect, it } from "vitest";
import {
  addChoice,
  dayLabel,
  folderLabel,
  folderName,
  moveSelection,
  percentOf,
  quote,
  scanMessage,
  splitAround,
  splitHighlights,
  updateMessage,
  whereLabel,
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

describe("whereLabel", () => {
  it("sayfa veya paragraf yazar", () => {
    expect(whereLabel({ page: 3, paragraph: null })).toBe("Sayfa 3");
    expect(whereLabel({ page: null, paragraph: 9 })).toBe("Paragraf 9");
    expect(whereLabel({ page: null, paragraph: null })).toBe("");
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

describe("splitAround", () => {
  it("cümleyi ilk eşleşmeden böler, sonraki eşleşmeler işaretli kalır", () => {
    expect(splitAround("bir iki\nüç iki", [{ start: 4, end: 7 }, { start: 11, end: 14 }])).toEqual({
      left: "bir ",
      hit: "iki",
      right: [
        { text: " üç ", hit: false },
        { text: "iki", hit: true },
      ],
    });
  });
  it("eşleşme yoksa bütün metin sağda kalır", () => {
    expect(splitAround("bir", [])).toEqual({ left: "", hit: "", right: [{ text: "bir", hit: false }] });
  });
});

describe("quote", () => {
  it("cümlenin ardından belge adını ve yerini yazar", () => {
    const snippet = { text: " Kira ödendi. ", highlights: [], page: 3, paragraph: null };
    expect(quote("Ornek.pdf", snippet)).toBe("“Kira ödendi.” (Ornek.pdf, sayfa 3)");
    expect(quote("Ornek.pdf", { ...snippet, page: null })).toBe("“Kira ödendi.” (Ornek.pdf)");
  });
});

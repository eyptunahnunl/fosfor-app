import { describe, expect, it } from "vitest";
import { folderLabel, moveSelection, splitHighlights, whereLabel } from "./text";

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

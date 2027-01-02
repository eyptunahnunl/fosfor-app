//! Taranmış sayfanın yönünü ve eğikliğini bulup düzeltir. Tesseract yaklaşık 2 dereceden
//! fazla eğik satırları okuyamaz.
//!
//! Yöntem Leptonica'nın `skew.c` dosyasındakiyle aynıdır (kod bizimdir): her satırdaki
//! noktaların koyuluğu toplanır. Sayfa düzgünse yazı satırlarının toplamı büyük, satır
//! aralarınınki küçüktür; komşu toplamlar arasındaki fark en büyük olduğunda açı doğrudur.

use crate::extract::PageImage;

/// Açı bu çözünürlüğe yakın küçültülmüş görüntüde aranır.
const SEARCH_DPI: u32 = 75;
/// İki yönde denenen en büyük açı, derece.
const MAX_ANGLE: f32 = 10.0;
/// Bundan küçük eğiklik Tesseract'ı etkilemez; görüntü boşuna bozulmasın.
const MIN_ANGLE: f32 = 0.3;
/// Kenarlardaki tarayıcı gölgesi ve siyah şerit açıyı yanıltmasın: her yandan atılan pay.
const MARGIN: usize = 25; // 1/25

/// Yazının yatay (dik sayfa) mı dikey (yan yatmış sayfa) mi durduğuna dair tahmin.
/// Yanılabilir (örneğin çerçeveli tablolar); kesin kararı okuma güveni verir.
pub fn looks_sideways(image: &PageImage) -> bool {
    let small = Small::new(image);
    small.turned().best_angle().1 > small.best_angle().1
}

/// Eğikliği giderir. Dik ve baş aşağı sayfada aynı çalışır.
pub fn deskew(image: PageImage) -> PageImage {
    let angle = Small::new(&image).best_angle().0;
    if angle.abs() < MIN_ANGLE {
        return image;
    }
    rotate(&image, angle)
}

/// Saat yönünde 90 derece çevirir.
pub fn turn_quarter(image: &PageImage) -> PageImage {
    PageImage {
        width: image.height,
        height: image.width,
        dpi: image.dpi,
        pixels: quarter(&image.pixels, image.width as usize),
    }
}

/// Baş aşağı çevirir: nokta sırası tersine döner.
pub fn turn_half(image: &PageImage) -> PageImage {
    PageImage {
        pixels: image.pixels.iter().rev().copied().collect(),
        ..*image
    }
}

/// `T: Copy`: hem bayt hem ondalık sayı dizilerinde kullanılır.
fn quarter<T: Copy>(pixels: &[T], width: usize) -> Vec<T> {
    let height = pixels.len() / width;
    let mut result = Vec::with_capacity(pixels.len());
    for x in 0..width {
        // Yeni satır, eski sütunun aşağıdan yukarıya okunuşudur.
        result.extend((0..height).rev().map(|y| pixels[y * width + x]));
    }
    result
}

/// Küçültülmüş sayfa; değerler koyuluktur (0 beyaz, 255 siyah).
struct Small {
    width: usize,
    dark: Vec<f32>,
}

impl Small {
    fn new(image: &PageImage) -> Small {
        let factor = (image.dpi / SEARCH_DPI).max(1) as usize;
        let (width, height) = (image.width as usize, image.height as usize);
        let columns = (width / MARGIN..width - width / MARGIN).step_by(factor);
        let rows = (height / MARGIN..height - height / MARGIN).step_by(factor);
        let mut dark = Vec::with_capacity(columns.len() * rows.len());
        for y in rows {
            for x in columns.clone() {
                // Küçük karenin ortalaması; görüntünün sonunda kare eksik kalabilir.
                let (mut sum, mut count) = (0, 0);
                for row in y..(y + factor).min(height) {
                    for &pixel in &image.pixels[row * width + x..][..factor.min(width - x)] {
                        sum += 255 - u32::from(pixel);
                        count += 1;
                    }
                }
                dark.push(sum as f32 / count as f32);
            }
        }
        Small {
            width: columns.len(),
            dark,
        }
    }

    fn turned(&self) -> Small {
        Small {
            width: self.dark.len() / self.width.max(1),
            dark: if self.width == 0 {
                Vec::new()
            } else {
                quarter(&self.dark, self.width)
            },
        }
    }

    /// En iyi açı (derece) ve puanı. Önce kaba, sonra ince aranır.
    fn best_angle(&self) -> (f32, f32) {
        let mut best = (0.0, self.score(0.0));
        for (range, step) in [(MAX_ANGLE, 0.5), (0.4, 0.1)] {
            let center = best.0;
            let steps = (range / step) as i32;
            for i in -steps..=steps {
                let angle = center + i as f32 * step;
                let score = self.score(angle);
                if score > best.1 {
                    best = (angle, score);
                }
            }
        }
        best
    }

    /// Satırlar `angle` kadar eğikmiş gibi toplanır; komşu toplamların farklarının karesi.
    fn score(&self, angle: f32) -> f32 {
        if self.width == 0 || self.dark.is_empty() {
            return 0.0;
        }
        let slope = angle.to_radians().tan();
        let height = self.dark.len() / self.width;
        let middle = self.width as f32 / 2.0;
        // Sütun başına dikey kayma bir kez hesaplanır.
        let shifts: Vec<isize> = (0..self.width)
            .map(|x| ((x as f32 - middle) * slope).round() as isize)
            .collect();
        let mut sums = vec![0.0_f32; height];
        for (y, row) in self.dark.chunks_exact(self.width).enumerate() {
            for (dark, shift) in row.iter().zip(&shifts) {
                // Sayfanın dışına düşen nokta sayılmaz.
                if let Some(sum) = sums.get_mut(y.wrapping_add_signed(*shift)) {
                    *sum += dark;
                }
            }
        }
        // Satır uzunluğuna ve sayısına bölünür: dik ve yan puanlar karşılaştırılabilsin.
        let differences = sums.windows(2).map(|pair| (pair[1] - pair[0]).powi(2));
        differences.sum::<f32>() / (self.width as f32).powi(2) / height as f32
    }
}

/// Görüntüyü ortası etrafında döndürür; boyut değişmez, açılan köşeler beyaz olur.
fn rotate(image: &PageImage, angle: f32) -> PageImage {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (width, height) = (image.width as usize, image.height as usize);
    let (middle_x, middle_y) = (width as f32 / 2.0, height as f32 / 2.0);
    let mut pixels = Vec::with_capacity(image.pixels.len());
    for y in 0..height {
        let dy = y as f32 - middle_y;
        for x in 0..width {
            let dx = x as f32 - middle_x;
            // Yeni noktanın eski görüntüdeki yeri iki nokta arasına düşer; çevresindeki
            // dört noktanın ağırlıklı ortalaması alınır.
            let from_x = middle_x + dx * cos + dy * sin;
            let from_y = middle_y - dx * sin + dy * cos;
            let inside = from_x >= 0.0
                && from_y >= 0.0
                && from_x < (width - 1) as f32
                && from_y < (height - 1) as f32;
            pixels.push(if inside {
                let (left, top) = (from_x as usize, from_y as usize);
                let (right_part, bottom_part) = (from_x.fract(), from_y.fract());
                let at = top * width + left;
                let mix =
                    |a: u8, b: u8| f32::from(a) * (1.0 - right_part) + f32::from(b) * right_part;
                let upper = mix(image.pixels[at], image.pixels[at + 1]);
                let lower = mix(image.pixels[at + width], image.pixels[at + width + 1]);
                (upper * (1.0 - bottom_part) + lower * bottom_part) as u8
            } else {
                255
            });
        }
    }
    PageImage { pixels, ..*image }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Yazı satırlarına benzeyen koyu şeritler; "kelimeler" alt alta gelmez.
    fn lines(width: u32, height: u32) -> PageImage {
        let margin = width / 6;
        let is_ink = |x: u32, y: u32| {
            let inside = (margin..width - margin).contains(&x);
            inside && y % 40 < 20 && (x + y / 40 * 37) % 90 < 70
        };
        let pixels = (0..width * height)
            .map(|i| if is_ink(i % width, i / width) { 0 } else { 255 })
            .collect();
        PageImage {
            width,
            height,
            dpi: 150,
            pixels,
        }
    }

    #[test]
    fn angle_is_found_and_removed() {
        let page = lines(1240, 1754);
        for angle in [-8.0, -3.0, 0.0, 1.0, 5.0] {
            let tilted = rotate(&page, angle);
            let (found, _) = Small::new(&tilted).best_angle();
            assert!(
                (found + angle).abs() <= 0.2,
                "{angle} derece, bulunan {found}"
            );
            let (left, _) = Small::new(&deskew(tilted)).best_angle();
            assert!(left.abs() <= 0.2, "{angle} derecede kalan {left}");
        }
    }

    #[test]
    fn sideways_page_is_noticed() {
        let page = lines(1240, 1754);
        assert!(!looks_sideways(&page));
        assert!(looks_sideways(&turn_quarter(&page)));
    }

    #[test]
    fn turns_move_the_pixels() {
        let page = PageImage {
            width: 2,
            height: 3,
            dpi: 72,
            pixels: vec![1, 2, 3, 4, 5, 6],
        };
        let turned = turn_quarter(&page);
        assert_eq!((turned.width, turned.height), (3, 2));
        assert_eq!(turned.pixels, [5, 3, 1, 6, 4, 2]);
        assert_eq!(turn_half(&page).pixels, [6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn tiny_and_blank_pages_are_left_alone() {
        for (width, height) in [(1, 1), (1, 500), (500, 1), (300, 300)] {
            let pixels = vec![255; (width * height) as usize];
            let image = deskew(PageImage {
                width,
                height,
                dpi: 300,
                pixels,
            });
            assert!(!looks_sideways(&image));
            assert!(image.pixels.iter().all(|&pixel| pixel == 255));
        }
    }
}

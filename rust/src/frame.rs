//! Кадр экрана в памяти (RGB, 8 бит) и простые операции над ним. На диск кадры не пишутся.

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// RGB построчно, 3 байта на пиксель
    pub data: Vec<u8>,
}

impl Frame {
    pub fn new(w: usize, h: usize) -> Frame {
        Frame { w, h, data: vec![0; w * h * 3] }
    }

    pub fn from_rgb(w: usize, h: usize, data: Vec<u8>) -> Frame {
        assert_eq!(data.len(), w * h * 3);
        Frame { w, h, data }
    }

    /// Из BGRA (как отдаёт Windows при захвате экрана).
    pub fn from_bgra(w: usize, h: usize, bgra: &[u8]) -> Frame {
        let mut data = Vec::with_capacity(w * h * 3);
        for px in bgra.chunks_exact(4).take(w * h) {
            data.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        Frame { w, h, data }
    }

    /// Для тестов и проверки по скриншоту.
    pub fn load(path: &std::path::Path) -> Result<Frame, String> {
        let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgb8();
        let (w, h) = img.dimensions();
        Ok(Frame { w: w as usize, h: h as usize, data: img.into_raw() })
    }

    #[inline]
    pub fn px(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    /// Вырезка [x0, x1) × [y0, y1) с обрезкой по краям.
    pub fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Frame {
        let (x1, y1) = (x1.min(self.w), y1.min(self.h));
        let (x0, y0) = (x0.min(x1), y0.min(y1));
        let (w, h) = (x1 - x0, y1 - y0);
        let mut data = Vec::with_capacity(w * h * 3);
        for y in y0..y1 {
            let s = (y * self.w + x0) * 3;
            data.extend_from_slice(&self.data[s..s + w * 3]);
        }
        Frame { w, h, data }
    }

    /// Поля заданного цвета вокруг кадра.
    pub fn pad(&self, top: usize, bottom: usize, left: usize, right: usize, rgb: [u8; 3]) -> Frame {
        let (w, h) = (self.w + left + right, self.h + top + bottom);
        let mut out = Frame { w, h, data: rgb.iter().copied().cycle().take(w * h * 3).collect() };
        for y in 0..self.h {
            let d = ((y + top) * w + left) * 3;
            let s = y * self.w * 3;
            out.data[d..d + self.w * 3].copy_from_slice(&self.data[s..s + self.w * 3]);
        }
        out
    }

    /// Увеличение повтором пикселей (как np.repeat в Python-версии).
    pub fn upscale_nearest(&self, k: usize) -> Frame {
        let (w, h) = (self.w * k, self.h * k);
        let mut data = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                data.extend_from_slice(&self.px(x / k, y / k));
            }
        }
        Frame { w, h, data }
    }

    /// Билинейное масштабирование с теми же координатами, что cv2.resize(INTER_LINEAR).
    pub fn resize(&self, nw: usize, nh: usize) -> Frame {
        if nw == self.w && nh == self.h {
            return self.clone();
        }
        let sx = self.w as f32 / nw as f32;
        let sy = self.h as f32 / nh as f32;
        let mut data = vec![0u8; nw * nh * 3];
        let xs: Vec<(usize, usize, f32)> = (0..nw)
            .map(|x| {
                let fx = ((x as f32 + 0.5) * sx - 0.5).max(0.0);
                let x0 = (fx as usize).min(self.w - 1);
                let x1 = (x0 + 1).min(self.w - 1);
                (x0, x1, fx - x0 as f32)
            })
            .collect();
        for y in 0..nh {
            let fy = ((y as f32 + 0.5) * sy - 0.5).max(0.0);
            let y0 = (fy as usize).min(self.h - 1);
            let y1 = (y0 + 1).min(self.h - 1);
            let wy = fy - y0 as f32;
            for (x, &(x0, x1, wx)) in xs.iter().enumerate() {
                for c in 0..3 {
                    let g = |xx: usize, yy: usize| self.data[(yy * self.w + xx) * 3 + c] as f32;
                    let top = g(x0, y0) * (1.0 - wx) + g(x1, y0) * wx;
                    let bot = g(x0, y1) * (1.0 - wx) + g(x1, y1) * wx;
                    data[(y * nw + x) * 3 + c] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        Frame { w: nw, h: nh, data }
    }

    /// Яркость с уменьшением в k раз (каждый k-й пиксель), как rgb[::k, ::k].mean(axis=2).
    pub fn luma_decimated(&self, k: usize) -> (usize, usize, Vec<f32>) {
        let (w, h) = (self.w.div_ceil(k), self.h.div_ceil(k));
        let mut out = Vec::with_capacity(w * h);
        for y in (0..self.h).step_by(k) {
            for x in (0..self.w).step_by(k) {
                let p = self.px(x, y);
                out.push((p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0);
            }
        }
        (w, h, out)
    }
}

/// Одноканальное изображение (яркость), f32.
#[derive(Clone, Debug)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub data: Vec<f32>,
}

impl Gray {
    pub fn new(w: usize, h: usize) -> Gray {
        Gray { w, h, data: vec![0.0; w * h] }
    }

    /// Яркость как cv2.COLOR_RGB2GRAY.
    pub fn from_frame(f: &Frame) -> Gray {
        let data = f.data.chunks_exact(3).map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect();
        Gray { w: f.w, h: f.h, data }
    }

    #[inline]
    pub fn at(&self, x: usize, y: usize) -> f32 {
        self.data[y * self.w + x]
    }

    /// Билинейная выборка; за краем — None (как cv2.remap с рамкой-константой, но такие точки просто не берём).
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> Option<f32> {
        if x < 0.0 || y < 0.0 || x > (self.w - 1) as f32 || y > (self.h - 1) as f32 {
            return None;
        }
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let top = self.at(x0, y0) * (1.0 - fx) + self.at(x1, y0) * fx;
        let bot = self.at(x0, y1) * (1.0 - fx) + self.at(x1, y1) * fx;
        Some(top * (1.0 - fy) + bot * fy)
    }

    /// Уменьшение в k раз усреднением блоков (как cv2.INTER_AREA при целом k).
    pub fn downscale(&self, k: usize) -> Gray {
        let (w, h) = (self.w / k, self.h / k);
        let mut out = Gray::new(w, h);
        let inv = 1.0 / (k * k) as f32;
        for y in 0..h {
            for x in 0..w {
                let mut s = 0.0;
                for yy in y * k..(y + 1) * k {
                    let row = &self.data[yy * self.w + x * k..yy * self.w + (x + 1) * k];
                    s += row.iter().sum::<f32>();
                }
                out.data[y * w + x] = s * inv;
            }
        }
        out
    }
}

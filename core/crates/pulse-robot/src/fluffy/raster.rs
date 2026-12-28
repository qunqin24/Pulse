//! Triangles into a small square image, four samples a pixel: coverage and
//! depth a sample, shading once a pixel, as a GPU's multisampling does.
use super::shader::{Pass, Uniforms, Varyings};

const SAMPLES: [[f32; 2]; 4] = [
    [0.375, 0.125],
    [0.875, 0.375],
    [0.125, 0.625],
    [0.625, 0.875],
];

pub struct Target {
    side: usize,
    depth: Vec<f32>,
    colour: Vec<[u8; 4]>,
}

impl Target {
    pub fn new(side: usize) -> Self {
        Self {
            side,
            depth: vec![f32::MAX; side * side * 4],
            colour: vec![[0; 4]; side * side * 4],
        }
    }

    pub fn triangle(&mut self, uniforms: &Uniforms<'_>, pass: Pass, corners: [&Varyings; 3]) {
        let half = self.side as f32 / 2.0;
        let per_unit = half / uniforms.radius;
        let at = corners.map(|c| [half + c.at[0] * per_unit, half + c.at[1] * per_unit]);
        let area = (at[1][0] - at[0][0]) * (at[2][1] - at[0][1])
            - (at[1][1] - at[0][1]) * (at[2][0] - at[0][0]);
        if area.abs() < 1e-6 {
            return;
        }
        let low = |axis: usize| at[0][axis].min(at[1][axis]).min(at[2][axis]);
        let high = |axis: usize| at[0][axis].max(at[1][axis]).max(at[2][axis]);
        let range = |axis: usize| {
            (low(axis).floor().max(0.0) as usize)
                ..(high(axis).ceil().max(0.0) as usize).min(self.side)
        };
        // Barycentric weights as planes over the image.
        let plane = |from: usize, to: usize| {
            let (a, b) = (at[from], at[to]);
            let dx = -(b[1] - a[1]) / area;
            let dy = (b[0] - a[0]) / area;
            [dx, dy, -(a[0] * dx + a[1] * dy)]
        };
        let planes = [plane(1, 2), plane(2, 0), plane(0, 1)];
        // Nearer is larger in the view's own z.
        let deep = corners.map(|c| -c.at[2]);
        let weigh = |x: f32, y: f32| planes.map(|p| p[0] * x + p[1] * y + p[2]);
        for y in range(1) {
            for x in range(0) {
                let mut covered = 0u8;
                let mut depths = [0.0; 4];
                let mut middle = [0.0; 3];
                let mut count = 0.0;
                let first = (y * self.side + x) * 4;
                for (sample, [dx, dy]) in SAMPLES.iter().enumerate() {
                    let w = weigh(x as f32 + dx, y as f32 + dy);
                    if w[0] < 0.0 || w[1] < 0.0 || w[2] < 0.0 {
                        continue;
                    }
                    let depth = w[0] * deep[0] + w[1] * deep[1] + w[2] * deep[2];
                    if depth > self.depth[first + sample] {
                        continue;
                    }
                    covered |= 1 << sample;
                    depths[sample] = depth;
                    count += 1.0;
                    for (sum, w) in middle.iter_mut().zip(w) {
                        *sum += w;
                    }
                }
                if covered == 0 {
                    continue;
                }
                // At the middle of what is covered, which is inside.
                let w = middle.map(|sum| sum / count);
                let mix = |of: fn(&Varyings) -> f32| {
                    w[0] * of(corners[0]) + w[1] * of(corners[1]) + w[2] * of(corners[2])
                };
                let v = Varyings {
                    at: [0.0; 3],
                    p: [mix(|v| v.p[0]), mix(|v| v.p[1]), mix(|v| v.p[2])],
                    n: [mix(|v| v.n[0]), mix(|v| v.n[1]), mix(|v| v.n[2])],
                    v: [mix(|v| v.v[0]), mix(|v| v.v[1]), mix(|v| v.v[2])],
                    height: mix(|v| v.height),
                    tip: mix(|v| v.tip),
                    variation: mix(|v| v.variation),
                    across: mix(|v| v.across),
                    pocket: mix(|v| v.pocket),
                };
                let Some(colour) = uniforms.fragment(&v, pass) else {
                    continue;
                };
                let byte = |value: f32| (value * 255.0 + 0.5) as u8;
                let pixel = [byte(colour[2]), byte(colour[1]), byte(colour[0]), 255];
                for (sample, depth) in depths.into_iter().enumerate() {
                    if covered & (1 << sample) != 0 {
                        self.depth[first + sample] = depth;
                        self.colour[first + sample] = pixel;
                    }
                }
            }
        }
    }

    /// The samples of each pixel together: premultiplied BGRA, row by row
    /// from the top.
    pub fn resolve(&self) -> Vec<u8> {
        self.colour
            .chunks_exact(4)
            .flat_map(|samples| {
                std::array::from_fn::<u8, 4, _>(|channel| {
                    let sum: u32 = samples.iter().map(|s| u32::from(s[channel])).sum();
                    ((sum + 2) / 4) as u8
                })
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colormap {
    Grayscale,
    RedYellow,
    BlueGreen,
    Red,
    Green,
    Blue,
    Bwr,
    Viridis,
    Plasma,
    Inferno,
    Turbo,
    Jet,
}

impl Colormap {
    pub const ALL: &'static [Colormap] = &[
        Colormap::Grayscale,
        Colormap::RedYellow,
        Colormap::BlueGreen,
        Colormap::Bwr,
        Colormap::Viridis,
        Colormap::Plasma,
        Colormap::Inferno,
        Colormap::Turbo,
        Colormap::Jet,
        Colormap::Red,
        Colormap::Green,
        Colormap::Blue,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            Colormap::Grayscale => "Grayscale",
            Colormap::RedYellow => "Hot (Red-Yellow)",
            Colormap::BlueGreen => "Cool (Blue-Green)",
            Colormap::Red => "Red",
            Colormap::Green => "Green",
            Colormap::Blue => "Blue",
            Colormap::Bwr => "Blue-White-Red",
            Colormap::Viridis => "Viridis",
            Colormap::Plasma => "Plasma",
            Colormap::Inferno => "Inferno",
            Colormap::Turbo => "Turbo",
            Colormap::Jet => "Jet",
        }
    }

    pub fn map(&self, t: f32, invert: bool) -> [u8; 3] {
        let mut u = t.clamp(0.0, 1.0);
        if invert {
            u = 1.0 - u;
        }
        match self {
            Colormap::Grayscale => {
                let v = (u * 255.0).round() as u8;
                [v, v, v]
            }
            Colormap::Red => [(u * 255.0).round() as u8, 0, 0],
            Colormap::Green => [0, (u * 255.0).round() as u8, 0],
            Colormap::Blue => [0, 0, (u * 255.0).round() as u8],
            Colormap::RedYellow => sample_stops(
                u,
                &[
                    (0.0, [0, 0, 0]),
                    (0.35, [180, 0, 0]),
                    (0.70, [255, 140, 0]),
                    (1.0, [255, 255, 180]),
                ],
            ),
            Colormap::BlueGreen => sample_stops(
                u,
                &[
                    (0.0, [0, 0, 0]),
                    (0.40, [0, 70, 220]),
                    (0.75, [0, 200, 220]),
                    (1.0, [160, 255, 210]),
                ],
            ),
            Colormap::Bwr => sample_stops(
                u,
                &[
                    (0.0, [20, 40, 200]),
                    (0.25, [90, 150, 255]),
                    (0.5, [245, 245, 245]),
                    (0.75, [255, 130, 100]),
                    (1.0, [200, 20, 30]),
                ],
            ),
            Colormap::Viridis => sample_stops(
                u,
                &[
                    (0.0, [68, 1, 84]),
                    (0.25, [59, 82, 139]),
                    (0.50, [33, 145, 140]),
                    (0.75, [94, 201, 98]),
                    (1.0, [253, 231, 37]),
                ],
            ),
            Colormap::Plasma => sample_stops(
                u,
                &[
                    (0.0, [13, 8, 135]),
                    (0.25, [126, 3, 168]),
                    (0.50, [204, 71, 120]),
                    (0.75, [248, 149, 64]),
                    (1.0, [240, 249, 33]),
                ],
            ),
            Colormap::Inferno => sample_stops(
                u,
                &[
                    (0.0, [0, 0, 4]),
                    (0.25, [87, 16, 110]),
                    (0.50, [188, 55, 84]),
                    (0.75, [249, 142, 9]),
                    (1.0, [252, 255, 164]),
                ],
            ),
            Colormap::Turbo => sample_stops(
                u,
                &[
                    (0.0, [48, 18, 59]),
                    (0.20, [70, 107, 227]),
                    (0.40, [40, 188, 235]),
                    (0.60, [110, 234, 121]),
                    (0.80, [251, 185, 56]),
                    (1.0, [122, 4, 3]),
                ],
            ),
            Colormap::Jet => sample_stops(
                u,
                &[
                    (0.0, [0, 0, 128]),
                    (0.25, [0, 128, 255]),
                    (0.50, [0, 255, 128]),
                    (0.75, [255, 255, 0]),
                    (1.0, [255, 0, 0]),
                ],
            ),
        }
    }
}

fn sample_stops(u: f32, stops: &[(f32, [u8; 3])]) -> [u8; 3] {
    if u <= stops[0].0 {
        return stops[0].1;
    }
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if u <= t1 {
            let f = if (t1 - t0).abs() < 1e-6 {
                0.0
            } else {
                (u - t0) / (t1 - t0)
            };
            return [
                lerp_u8(c0[0], c1[0], f),
                lerp_u8(c0[1], c1[1], f),
                lerp_u8(c0[2], c1[2], f),
            ];
        }
    }
    stops[stops.len() - 1].1
}

#[inline]
fn lerp_u8(a: u8, b: u8, f: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * f).round().clamp(0.0, 255.0) as u8
}

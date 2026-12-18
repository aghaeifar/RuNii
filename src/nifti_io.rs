use flate2::read::GzDecoder;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct NiftiHeader {
    pub sizeof_hdr: i32,
    pub dim: [i16; 8],
    pub intent_p1: f32,
    pub intent_p2: f32,
    pub intent_p3: f32,
    pub intent_code: i16,
    pub datatype: i16,
    pub bitpix: i16,
    pub slice_start: i16,
    pub pixdim: [f32; 8],
    pub vox_offset: f32,
    pub scl_slope: f32,
    pub scl_inter: f32,
    pub slice_end: i16,
    pub slice_code: u8,
    pub xyzt_units: u8,
    pub cal_max: f32,
    pub cal_min: f32,
    pub slice_duration: f32,
    pub toffset: f32,
    pub descrip: String,
    pub aux_file: String,
    pub qform_code: i16,
    pub sform_code: i16,
    pub quatern_b: f32,
    pub quatern_c: f32,
    pub quatern_d: f32,
    pub qoffset_x: f32,
    pub qoffset_y: f32,
    pub qoffset_z: f32,
    pub srow_x: [f32; 4],
    pub srow_y: [f32; 4],
    pub srow_z: [f32; 4],
    pub intent_name: String,
    pub magic: String,
    pub big_endian: bool,
}

impl NiftiHeader {
    pub fn datatype_name(&self) -> &'static str {
        match self.datatype {
            2 => "UINT8",
            4 => "INT16",
            8 => "INT32",
            16 => "FLOAT32",
            64 => "FLOAT64",
            256 => "INT8",
            512 => "UINT16",
            768 => "UINT32",
            1024 => "INT64",
            1280 => "UINT64",
            _ => "UNKNOWN",
        }
    }

    pub fn spatial_units_name(&self) -> &'static str {
        match self.xyzt_units & 0x07 {
            1 => "m",
            2 => "mm",
            3 => "um",
            _ => "unknown",
        }
    }

    pub fn temporal_units_name(&self) -> &'static str {
        match self.xyzt_units & 0x38 {
            8 => "sec",
            16 => "msec",
            24 => "usec",
            32 => "Hz",
            40 => "ppm",
            48 => "rad/s",
            _ => "unknown",
        }
    }

    pub fn xform_code_name(code: i16) -> &'static str {
        match code {
            0 => "Unknown (0)",
            1 => "Scanner Anat (1)",
            2 => "Aligned Anat (2)",
            3 => "Talairach (3)",
            4 => "MNI 152 (4)",
            5 => "Template Other (5)",
            _ => "Other",
        }
    }

    /// Compute the 4x4 voxel-to-world affine matrix (row-major).
    /// Prefers sform if sform_code > 0, then qform if qform_code > 0, else diagonal pixdim.
    pub fn affine(&self) -> [[f64; 4]; 4] {
        if self.sform_code > 0 {
            let m = [
                [
                    self.srow_x[0] as f64,
                    self.srow_x[1] as f64,
                    self.srow_x[2] as f64,
                    self.srow_x[3] as f64,
                ],
                [
                    self.srow_y[0] as f64,
                    self.srow_y[1] as f64,
                    self.srow_y[2] as f64,
                    self.srow_y[3] as f64,
                ],
                [
                    self.srow_z[0] as f64,
                    self.srow_z[1] as f64,
                    self.srow_z[2] as f64,
                    self.srow_z[3] as f64,
                ],
                [0.0, 0.0, 0.0, 1.0],
            ];
            if invert_affine(&m).is_some() {
                return m;
            }
        }
        if self.qform_code > 0 {
            let b = self.quatern_b as f64;
            let c = self.quatern_c as f64;
            let d = self.quatern_d as f64;
            let a = (1.0 - (b * b + c * c + d * d)).max(0.0).sqrt();
            let qfac = if self.pixdim[0] < 0.0 { -1.0 } else { 1.0 };
            let dx = if self.pixdim[1] > 0.0 { self.pixdim[1] as f64 } else { 1.0 };
            let dy = if self.pixdim[2] > 0.0 { self.pixdim[2] as f64 } else { 1.0 };
            let dz = (if self.pixdim[3] > 0.0 { self.pixdim[3] as f64 } else { 1.0 }) * qfac;

            let r00 = a * a + b * b - c * c - d * d;
            let r01 = 2.0 * (b * c - a * d);
            let r02 = 2.0 * (b * d + a * c);
            let r10 = 2.0 * (b * c + a * d);
            let r11 = a * a + c * c - b * b - d * d;
            let r12 = 2.0 * (c * d - a * b);
            let r20 = 2.0 * (b * d - a * c);
            let r21 = 2.0 * (c * d + a * b);
            let r22 = a * a + d * d - b * b - c * c;

            return [
                [r00 * dx, r01 * dy, r02 * dz, self.qoffset_x as f64],
                [r10 * dx, r11 * dy, r12 * dz, self.qoffset_y as f64],
                [r20 * dx, r21 * dy, r22 * dz, self.qoffset_z as f64],
                [0.0, 0.0, 0.0, 1.0],
            ];
        }
        let dx = if self.pixdim[1] > 0.0 { self.pixdim[1] as f64 } else { 1.0 };
        let dy = if self.pixdim[2] > 0.0 { self.pixdim[2] as f64 } else { 1.0 };
        let dz = if self.pixdim[3] > 0.0 { self.pixdim[3] as f64 } else { 1.0 };
        [
            [dx, 0.0, 0.0, 0.0],
            [0.0, dy, 0.0, 0.0],
            [0.0, 0.0, dz, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnatAxes {
    /// For each anatomical RAS axis (0 = L->R (+X), 1 = P->A (+Y), 2 = I->S (+Z)):
    /// which voxel axis (0, 1, or 2) is most aligned with it.
    pub vox_axis: [usize; 3],
    /// +1 if increasing that voxel index moves toward +R / +A / +S,
    /// -1 if increasing that voxel index moves toward -L / -P / -I.
    pub sign: [i8; 3],
}

impl AnatAxes {
    /// Derive the closest axis-aligned permutation and signs from a 4x4 voxel->world (RAS+) affine.
    pub fn from_affine(m: &[[f64; 4]; 4]) -> Self {
        // Normalize each column (voxel axis direction in RAS world space)
        let mut cols = [[0.0f64; 3]; 3];
        for c in 0..3 {
            let v = [m[0][c], m[1][c], m[2][c]];
            let norm = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if norm > 1e-12 {
                cols[c] = [v[0] / norm, v[1] / norm, v[2] / norm];
            } else {
                cols[c][c] = 1.0;
            }
        }

        // Test all 6 permutations of voxel axes -> anatomical axes (0=LR, 1=PA, 2=IS)
        const PERMS: [[usize; 3]; 6] = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        let mut best_perm = [0, 1, 2];
        let mut best_score = -1.0f64;
        for p in PERMS {
            let score = cols[p[0]][0].abs() + cols[p[1]][1].abs() + cols[p[2]][2].abs();
            if score > best_score {
                best_score = score;
                best_perm = p;
            }
        }

        let mut sign = [1i8; 3];
        for a in 0..3 {
            sign[a] = if cols[best_perm[a]][a] >= 0.0 { 1 } else { -1 };
        }
        Self {
            vox_axis: best_perm,
            sign,
        }
    }

    /// Convert an anatomical coordinate `s` (0..dim-1, increasing toward +R/+A/+S)
    /// into a voxel index along `vox_axis[anat_axis]`.
    #[inline]
    pub fn anat_to_vox(&self, anat_axis: usize, s: usize, dim: usize) -> usize {
        if self.sign[anat_axis] > 0 {
            s.min(dim.saturating_sub(1))
        } else {
            dim.saturating_sub(1).saturating_sub(s)
        }
    }

    /// Convert a voxel index along `vox_axis[anat_axis]` into an anatomical coordinate
    /// `s` (0..dim-1, increasing toward +R/+A/+S).
    #[inline]
    pub fn vox_to_anat(&self, anat_axis: usize, v: usize, dim: usize) -> usize {
        if self.sign[anat_axis] > 0 {
            v.min(dim.saturating_sub(1))
        } else {
            dim.saturating_sub(1).saturating_sub(v)
        }
    }
}

#[derive(Clone)]
pub struct NiftiVolume {
    pub path: PathBuf,
    pub header: NiftiHeader,
    pub dims: [usize; 5], // [nx, ny, nz, nt, nu]
    pub pixdim: [f32; 3], // [dx, dy, dz] in mm
    pub affine: [[f64; 4]; 4],
    pub inv_affine: [[f64; 4]; 4],
    pub anat: AnatAxes,
    pub data: Vec<f32>, // Fortran order: x + nx * (y + ny * (z + nz * (t + nt * u)))
    pub data_min: f32,
    pub data_max: f32,
    pub robust_min: f32,
    pub robust_max: f32,
}

impl NiftiVolume {
    pub fn load(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Failed to open {:?}: {}", path, e))?;
        let mut reader = BufReader::new(file);

        let mut magic_bytes = [0u8; 2];
        reader
            .read_exact(&mut magic_bytes)
            .map_err(|e| format!("Failed to read header bytes: {}", e))?;

        let file2 = File::open(path).map_err(|e| format!("Failed to reopen {:?}: {}", path, e))?;
        let mut raw = Vec::new();
        if magic_bytes == [0x1f, 0x8b] {
            let mut gz = GzDecoder::new(BufReader::new(file2));
            gz.read_to_end(&mut raw)
                .map_err(|e| format!("Failed to decompress .nii.gz: {}", e))?;
        } else {
            let mut r = BufReader::new(file2);
            r.read_to_end(&mut raw)
                .map_err(|e| format!("Failed to read .nii file: {}", e))?;
        }

        if raw.len() < 348 {
            return Err("File is too small to be a valid NIfTI-1 file (< 348 bytes)".into());
        }

        let sizeof_le = i32::from_le_bytes(raw[0..4].try_into().unwrap());
        let sizeof_be = i32::from_be_bytes(raw[0..4].try_into().unwrap());
        let big_endian = if sizeof_le == 348 {
            false
        } else if sizeof_be == 348 {
            true
        } else {
            return Err(format!(
                "Unsupported NIfTI header size: {} (only NIfTI-1 348-byte headers supported)",
                sizeof_le
            ));
        };

        let header = parse_header(&raw[0..348], big_endian)?;
        let nx = header.dim[1].max(1) as usize;
        let ny = header.dim[2].max(1) as usize;
        let nz = header.dim[3].max(1) as usize;
        let nt = if header.dim[0] >= 4 && header.dim[4] > 1 {
            header.dim[4] as usize
        } else {
            1
        };
        let nu = if header.dim[0] >= 5 && header.dim[5] > 1 {
            header.dim[5] as usize
        } else {
            1
        };

        let vox_offset = (header.vox_offset.max(348.0)) as usize;
        let total_voxels = nx
            .checked_mul(ny)
            .and_then(|v| v.checked_mul(nz))
            .and_then(|v| v.checked_mul(nt))
            .and_then(|v| v.checked_mul(nu))
            .ok_or_else(|| "Volume dimensions overflow".to_string())?;

        let bytes_per_voxel = match header.datatype {
            2 | 256 => 1usize,
            4 | 512 => 2usize,
            8 | 16 | 768 => 4usize,
            64 | 1024 | 1280 => 8usize,
            other => return Err(format!("Unsupported NIfTI datatype code: {}", other)),
        };

        let needed_bytes = vox_offset
            .checked_add(
                total_voxels
                    .checked_mul(bytes_per_voxel)
                    .ok_or("Byte size overflow")?,
            )
            .ok_or("Byte offset overflow")?;

        if raw.len() < needed_bytes {
            return Err(format!(
                "Unexpected EOF: expected {} bytes of voxel data, file has {} bytes",
                needed_bytes,
                raw.len()
            ));
        }

        let slope = if header.scl_slope == 0.0 || !header.scl_slope.is_finite() {
            1.0f64
        } else {
            header.scl_slope as f64
        };
        let inter = if header.scl_slope == 0.0 || !header.scl_inter.is_finite() {
            0.0f64
        } else {
            header.scl_inter as f64
        };

        let slice = &raw[vox_offset..needed_bytes];
        let mut data = Vec::with_capacity(total_voxels);
        let mut data_min = f32::INFINITY;
        let mut data_max = f32::NEG_INFINITY;

        for chunk in slice.chunks_exact(bytes_per_voxel) {
            let v_raw: f64 = decode_voxel(chunk, header.datatype, big_endian);
            let v = (v_raw * slope + inter) as f32;
            if v.is_finite() {
                if v < data_min {
                    data_min = v;
                }
                if v > data_max {
                    data_max = v;
                }
            }
            data.push(v);
        }

        if !data_min.is_finite() || !data_max.is_finite() {
            data_min = 0.0;
            data_max = 1.0;
        }
        if (data_max - data_min).abs() < 1e-12 {
            data_max = data_min + 1.0;
        }

        let (robust_min, robust_max) = compute_robust_range(&data, data_min, data_max);

        let affine = header.affine();
        let inv_affine = invert_affine(&affine).unwrap_or([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        let anat = AnatAxes::from_affine(&affine);

        let pixdim = [
            if header.pixdim[1] > 0.0 { header.pixdim[1] } else { 1.0 },
            if header.pixdim[2] > 0.0 { header.pixdim[2] } else { 1.0 },
            if header.pixdim[3] > 0.0 { header.pixdim[3] } else { 1.0 },
        ];

        Ok(Self {
            path: path.to_path_buf(),
            header,
            dims: [nx, ny, nz, nt, nu],
            pixdim,
            affine,
            inv_affine,
            anat,
            data,
            data_min,
            data_max,
            robust_min,
            robust_max,
        })
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize, t: usize, u: usize) -> f32 {
        let [nx, ny, nz, nt, nu] = self.dims;
        if x >= nx || y >= ny || z >= nz || t >= nt || u >= nu {
            return f32::NAN;
        }
        self.data[x + nx * (y + ny * (z + nz * (t + nt * u)))]
    }

    fn volume_slice(&self, t: usize, u: usize) -> &[f32] {
        let [nx, ny, nz, nt, nu] = self.dims;
        let t_clamped = t.min(nt.saturating_sub(1));
        let u_clamped = u.min(nu.saturating_sub(1));
        let vol_len = nx * ny * nz;
        let start = (t_clamped + nt * u_clamped) * vol_len;
        let end = (start + vol_len).min(self.data.len());
        &self.data[start..end]
    }

    pub fn volume_min_max(&self, t: usize, u: usize) -> (f32, f32) {
        if self.dims[3] <= 1 && self.dims[4] <= 1 {
            return (self.data_min, self.data_max);
        }
        let mut vmin = f32::INFINITY;
        let mut vmax = f32::NEG_INFINITY;
        for &v in self.volume_slice(t, u) {
            if v.is_finite() {
                if v < vmin {
                    vmin = v;
                }
                if v > vmax {
                    vmax = v;
                }
            }
        }
        if !vmin.is_finite() || !vmax.is_finite() {
            vmin = 0.0;
            vmax = 1.0;
        }
        if (vmax - vmin).abs() < 1e-12 {
            vmax = vmin + 1.0;
        }
        (vmin, vmax)
    }

    pub fn volume_robust_range(&self, t: usize, u: usize) -> (f32, f32) {
        if self.dims[3] <= 1 && self.dims[4] <= 1 {
            return (self.robust_min, self.robust_max);
        }
        let (vmin, vmax) = self.volume_min_max(t, u);
        compute_robust_range(self.volume_slice(t, u), vmin, vmax)
    }

    pub fn voxel_to_world(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        let m = &self.affine;
        [
            m[0][0] * x + m[0][1] * y + m[0][2] * z + m[0][3],
            m[1][0] * x + m[1][1] * y + m[1][2] * z + m[1][3],
            m[2][0] * x + m[2][1] * y + m[2][2] * z + m[2][3],
        ]
    }

    pub fn world_to_voxel(&self, wx: f64, wy: f64, wz: f64) -> [f64; 3] {
        let m = &self.inv_affine;
        [
            m[0][0] * wx + m[0][1] * wy + m[0][2] * wz + m[0][3],
            m[1][0] * wx + m[1][1] * wy + m[1][2] * wz + m[1][3],
            m[2][0] * wx + m[2][1] * wy + m[2][2] * wz + m[2][3],
        ]
    }

    pub fn sample_world_nearest(
        &self,
        wx: f64,
        wy: f64,
        wz: f64,
        t: usize,
        u: usize,
    ) -> Option<f32> {
        let v = self.world_to_voxel(wx, wy, wz);
        let ix = v[0].round() as isize;
        let iy = v[1].round() as isize;
        let iz = v[2].round() as isize;
        if ix < 0
            || iy < 0
            || iz < 0
            || ix >= self.dims[0] as isize
            || iy >= self.dims[1] as isize
            || iz >= self.dims[2] as isize
        {
            return None;
        }
        let t_clamped = t.min(self.dims[3].saturating_sub(1));
        let u_clamped = u.min(self.dims[4].saturating_sub(1));
        Some(self.get(ix as usize, iy as usize, iz as usize, t_clamped, u_clamped))
    }

    pub fn same_grid_as(&self, other: &NiftiVolume) -> bool {
        if self.dims[0..3] != other.dims[0..3] {
            return false;
        }
        for r in 0..3 {
            for c in 0..4 {
                if (self.affine[r][c] - other.affine[r][c]).abs() > 1e-4 {
                    return false;
                }
            }
        }
        true
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.to_string_lossy().to_string())
    }
}

fn compute_robust_range(data: &[f32], fallback_min: f32, fallback_max: f32) -> (f32, f32) {
    let step = (data.len() / 50_000).max(1);
    let mut sample: Vec<f32> = data
        .iter()
        .step_by(step)
        .copied()
        .filter(|v| v.is_finite() && *v != 0.0)
        .collect();
    if sample.len() < 16 {
        return (fallback_min, fallback_max);
    }
    sample.sort_by(|a, b| a.total_cmp(b));
    let lo = sample[(sample.len() as f32 * 0.02) as usize];
    let hi = sample[((sample.len() as f32 * 0.98) as usize).min(sample.len() - 1)];
    if (hi - lo).abs() < 1e-12 {
        (fallback_min, fallback_max)
    } else {
        (lo, hi)
    }
}

#[inline]
fn decode_voxel(bytes: &[u8], datatype: i16, be: bool) -> f64 {
    match datatype {
        2 => bytes[0] as f64,
        256 => (bytes[0] as i8) as f64,
        4 => {
            let a: [u8; 2] = bytes.try_into().unwrap();
            (if be { i16::from_be_bytes(a) } else { i16::from_le_bytes(a) }) as f64
        }
        512 => {
            let a: [u8; 2] = bytes.try_into().unwrap();
            (if be { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) }) as f64
        }
        8 => {
            let a: [u8; 4] = bytes.try_into().unwrap();
            (if be { i32::from_be_bytes(a) } else { i32::from_le_bytes(a) }) as f64
        }
        768 => {
            let a: [u8; 4] = bytes.try_into().unwrap();
            (if be { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) }) as f64
        }
        16 => {
            let a: [u8; 4] = bytes.try_into().unwrap();
            (if be { f32::from_be_bytes(a) } else { f32::from_le_bytes(a) }) as f64
        }
        64 => {
            let a: [u8; 8] = bytes.try_into().unwrap();
            if be { f64::from_be_bytes(a) } else { f64::from_le_bytes(a) }
        }
        1024 => {
            let a: [u8; 8] = bytes.try_into().unwrap();
            (if be { i64::from_be_bytes(a) } else { i64::from_le_bytes(a) }) as f64
        }
        1280 => {
            let a: [u8; 8] = bytes.try_into().unwrap();
            (if be { u64::from_be_bytes(a) } else { u64::from_le_bytes(a) }) as f64
        }
        _ => 0.0,
    }
}

fn read_i16(buf: &[u8], off: usize, be: bool) -> i16 {
    let a: [u8; 2] = buf[off..off + 2].try_into().unwrap();
    if be { i16::from_be_bytes(a) } else { i16::from_le_bytes(a) }
}

fn read_i32(buf: &[u8], off: usize, be: bool) -> i32 {
    let a: [u8; 4] = buf[off..off + 4].try_into().unwrap();
    if be { i32::from_be_bytes(a) } else { i32::from_le_bytes(a) }
}

fn read_f32(buf: &[u8], off: usize, be: bool) -> f32 {
    let a: [u8; 4] = buf[off..off + 4].try_into().unwrap();
    if be { f32::from_be_bytes(a) } else { f32::from_le_bytes(a) }
}

fn read_cstr(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

fn parse_header(buf: &[u8], be: bool) -> Result<NiftiHeader, String> {
    let mut dim = [0i16; 8];
    for i in 0..8 {
        dim[i] = read_i16(buf, 40 + i * 2, be);
    }
    let mut pixdim = [0f32; 8];
    for i in 0..8 {
        pixdim[i] = read_f32(buf, 76 + i * 4, be);
    }
    let mut srow_x = [0f32; 4];
    let mut srow_y = [0f32; 4];
    let mut srow_z = [0f32; 4];
    for i in 0..4 {
        srow_x[i] = read_f32(buf, 280 + i * 4, be);
        srow_y[i] = read_f32(buf, 296 + i * 4, be);
        srow_z[i] = read_f32(buf, 312 + i * 4, be);
    }

    Ok(NiftiHeader {
        sizeof_hdr: read_i32(buf, 0, be),
        dim,
        intent_p1: read_f32(buf, 56, be),
        intent_p2: read_f32(buf, 60, be),
        intent_p3: read_f32(buf, 64, be),
        intent_code: read_i16(buf, 68, be),
        datatype: read_i16(buf, 70, be),
        bitpix: read_i16(buf, 72, be),
        slice_start: read_i16(buf, 74, be),
        pixdim,
        vox_offset: read_f32(buf, 108, be),
        scl_slope: read_f32(buf, 112, be),
        scl_inter: read_f32(buf, 116, be),
        slice_end: read_i16(buf, 120, be),
        slice_code: buf[122],
        xyzt_units: buf[123],
        cal_max: read_f32(buf, 124, be),
        cal_min: read_f32(buf, 128, be),
        slice_duration: read_f32(buf, 132, be),
        toffset: read_f32(buf, 136, be),
        descrip: read_cstr(&buf[148..228]),
        aux_file: read_cstr(&buf[228..252]),
        qform_code: read_i16(buf, 252, be),
        sform_code: read_i16(buf, 254, be),
        quatern_b: read_f32(buf, 256, be),
        quatern_c: read_f32(buf, 260, be),
        quatern_d: read_f32(buf, 264, be),
        qoffset_x: read_f32(buf, 268, be),
        qoffset_y: read_f32(buf, 272, be),
        qoffset_z: read_f32(buf, 276, be),
        srow_x,
        srow_y,
        srow_z,
        intent_name: read_cstr(&buf[328..344]),
        magic: read_cstr(&buf[344..348]),
        big_endian: be,
    })
}

/// Invert a 4x4 affine matrix (last row assumed [0, 0, 0, 1]).
pub fn invert_affine(m: &[[f64; 4]; 4]) -> Option<[[f64; 4]; 4]> {
    let a = m[0][0];
    let b = m[0][1];
    let c = m[0][2];
    let d = m[1][0];
    let e = m[1][1];
    let f = m[1][2];
    let g = m[2][0];
    let h = m[2][1];
    let i = m[2][2];

    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;

    let r00 = (e * i - f * h) * inv_det;
    let r01 = (c * h - b * i) * inv_det;
    let r02 = (b * f - c * e) * inv_det;
    let r10 = (f * g - d * i) * inv_det;
    let r11 = (a * i - c * g) * inv_det;
    let r12 = (c * d - a * f) * inv_det;
    let r20 = (d * h - e * g) * inv_det;
    let r21 = (b * g - a * h) * inv_det;
    let r22 = (a * e - b * d) * inv_det;

    let tx = m[0][3];
    let ty = m[1][3];
    let tz = m[2][3];

    let itx = -(r00 * tx + r01 * ty + r02 * tz);
    let ity = -(r10 * tx + r11 * ty + r12 * tz);
    let itz = -(r20 * tx + r21 * ty + r22 * tz);

    Some([
        [r00, r01, r02, itx],
        [r10, r11, r12, ity],
        [r20, r21, r22, itz],
        [0.0, 0.0, 0.0, 1.0],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn loads_sample_fieldmap_nifti() {
        let p = Path::new(
            r"D:\WS\WIP_NX2504\ProgramData\MriCustomer\Ice\ShimToolbox\ShimToolbox_Fieldmap_3mm.nii",
        );
        if !p.exists() {
            return;
        }
        let vol = NiftiVolume::load(p).expect("sample NIfTI should load cleanly");
        assert_eq!(vol.dims, [76, 76, 64, 1, 1]);
        assert_eq!(vol.header.datatype, 64);
        assert!((vol.pixdim[0] - 3.0).abs() < 1e-3);

        // Verify voxel -> world -> voxel roundtrip
        let w = vol.voxel_to_world(38.0, 38.0, 32.0);
        let v = vol.world_to_voxel(w[0], w[1], w[2]);
        assert!((v[0] - 38.0).abs() < 1e-4);
        assert!((v[1] - 38.0).abs() < 1e-4);
        assert!((v[2] - 32.0).abs() < 1e-4);

        // Verify anatomical RAS+ axis mapping:
        // Moving from s=0 to s=dim-1 along anat axis 0 (L->R) must increase world X,
        // axis 1 (P->A) must increase world Y, axis 2 (I->S) must increase world Z.
        for anat_axis in 0..3 {
            let va = vol.anat.vox_axis[anat_axis];
            let dim = vol.dims[va];
            let mut v0 = [0.0f64; 3];
            let mut v1 = [0.0f64; 3];
            v0[va] = vol.anat.anat_to_vox(anat_axis, 0, dim) as f64;
            v1[va] = vol.anat.anat_to_vox(anat_axis, dim - 1, dim) as f64;
            let w0 = vol.voxel_to_world(v0[0], v0[1], v0[2]);
            let w1 = vol.voxel_to_world(v1[0], v1[1], v1[2]);
            assert!(
                w1[anat_axis] > w0[anat_axis],
                "anat_axis {} should increase world coord: {} -> {}",
                anat_axis,
                w0[anat_axis],
                w1[anat_axis]
            );
        }
    }

    #[test]
    fn loads_4d_gzipped_nifti() {
        let mut hdr = vec![0u8; 352];
        hdr[0..4].copy_from_slice(&348i32.to_le_bytes());
        // dim = [4, 2, 3, 4, 5, ...]
        for (i, d) in [4i16, 2, 3, 4, 5].iter().enumerate() {
            hdr[40 + i * 2..42 + i * 2].copy_from_slice(&d.to_le_bytes());
        }
        // datatype = FLOAT32 (16), bitpix = 32
        hdr[70..72].copy_from_slice(&16i16.to_le_bytes());
        hdr[72..74].copy_from_slice(&32i16.to_le_bytes());
        // pixdim = [1, 2, 2, 2, 1]
        for (i, p) in [1.0f32, 2.0, 2.0, 2.0, 1.0].iter().enumerate() {
            hdr[76 + i * 4..80 + i * 4].copy_from_slice(&p.to_le_bytes());
        }
        // vox_offset = 352
        hdr[108..112].copy_from_slice(&352.0f32.to_le_bytes());
        hdr[344..348].copy_from_slice(b"n+1\0");

        let total = 2 * 3 * 4 * 5;
        for idx in 0..total {
            hdr.extend_from_slice(&(idx as f32).to_le_bytes());
        }

        let tmp = std::env::temp_dir().join("runii_test_4d.nii.gz");
        {
            let f = File::create(&tmp).unwrap();
            let mut enc = GzEncoder::new(f, Compression::default());
            enc.write_all(&hdr).unwrap();
            enc.finish().unwrap();
        }

        let vol = NiftiVolume::load(&tmp).expect("4D .nii.gz should load");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(vol.dims, [2, 3, 4, 5, 1]);
        // Fortran order: x=1, y=2, z=3, t=4, u=0 -> 1 + 2*(2 + 3*(3 + 4*4)) = 1 + 2*(2 + 57) = 119
        assert_eq!(vol.get(1, 2, 3, 4, 0), 119.0);

        // Per-volume min/max in 4D: each volume has 24 voxels
        assert_eq!(vol.volume_min_max(0, 0), (0.0, 23.0));
        assert_eq!(vol.volume_min_max(4, 0), (96.0, 119.0));
        let (rmin0, rmax0) = vol.volume_robust_range(0, 0);
        let (rmin4, rmax4) = vol.volume_robust_range(4, 0);
        assert!(rmin0 >= 0.0 && rmax0 <= 23.0);
        assert!(rmin4 >= 96.0 && rmax4 <= 119.0);
    }

    #[test]
    fn loads_5d_nifti() {
        let mut hdr = vec![0u8; 352];
        hdr[0..4].copy_from_slice(&348i32.to_le_bytes());
        // dim = [5, 2, 2, 2, 3, 4]
        for (i, d) in [5i16, 2, 2, 2, 3, 4].iter().enumerate() {
            hdr[40 + i * 2..42 + i * 2].copy_from_slice(&d.to_le_bytes());
        }
        hdr[70..72].copy_from_slice(&16i16.to_le_bytes());
        hdr[72..74].copy_from_slice(&32i16.to_le_bytes());
        for (i, p) in [1.0f32, 1.0, 1.0, 1.0, 1.0, 1.0].iter().enumerate() {
            hdr[76 + i * 4..80 + i * 4].copy_from_slice(&p.to_le_bytes());
        }
        hdr[108..112].copy_from_slice(&352.0f32.to_le_bytes());
        hdr[344..348].copy_from_slice(b"n+1\0");

        let total = 2 * 2 * 2 * 3 * 4;
        for idx in 0..total {
            hdr.extend_from_slice(&(idx as f32).to_le_bytes());
        }

        let tmp = std::env::temp_dir().join("runii_test_5d.nii");
        std::fs::write(&tmp, &hdr).unwrap();

        let vol = NiftiVolume::load(&tmp).expect("5D .nii should load");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(vol.dims, [2, 2, 2, 3, 4]);
        // Fortran order: x=1, y=1, z=1, t=2, u=3 -> 1 + 2*(1 + 2*(1 + 2*(2 + 3*3))) = 95
        assert_eq!(vol.get(1, 1, 1, 2, 3), 95.0);
        // Each 3D volume has 8 voxels; (t=2, u=3) is volume index 2 + 3*3 = 11 -> [88, 95]
        assert_eq!(vol.volume_min_max(2, 3), (88.0, 95.0));
        assert_eq!(vol.volume_min_max(0, 1), (24.0, 31.0));
    }
}

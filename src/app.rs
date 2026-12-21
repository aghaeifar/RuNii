use crate::colormaps::Colormap;
use crate::nifti_io::NiftiVolume;
use crate::watcher::FileStamp;
use crate::yoke::YokeSync;
use egui::{Color32, ColorImage, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewLayout {
    Orthogonal,
    Axial,
    Coronal,
    Sagittal,
}

impl ViewLayout {
    fn label(&self) -> &'static str {
        match self {
            ViewLayout::Orthogonal => "Orthogonal",
            ViewLayout::Axial => "Axial",
            ViewLayout::Coronal => "Coronal",
            ViewLayout::Sagittal => "Sagittal",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlicePlane {
    Axial,
    Coronal,
    Sagittal,
}

pub struct ImageLayer {
    pub volume: NiftiVolume,
    pub stamp: Option<FileStamp>,
    pub file_changed: bool,
    pub visible: bool,
    pub opacity: f32,
    pub colormap: Colormap,
    pub grayscale: bool,
    pub invert_colormap: bool,
    pub min_val: f32,
    pub max_val: f32,
    pub zero_transparent: bool,
    pub hide_below_min: bool,
}

impl ImageLayer {
    fn new(volume: NiftiVolume, is_overlay: bool, overlay_idx: usize) -> Self {
        let stamp = FileStamp::capture(&volume.path);
        let colormap = if !is_overlay {
            Colormap::Jet
        } else {
            const OVERLAY_MAPS: [Colormap; 5] = [
                Colormap::RedYellow,
                Colormap::BlueGreen,
                Colormap::Viridis,
                Colormap::Bwr,
                Colormap::Plasma,
            ];
            OVERLAY_MAPS[overlay_idx % OVERLAY_MAPS.len()]
        };
        let min_val = volume.robust_min;
        let max_val = volume.robust_max;
        Self {
            volume,
            stamp,
            file_changed: false,
            visible: true,
            opacity: if is_overlay { 0.65 } else { 1.0 },
            colormap,
            grayscale: false,
            invert_colormap: false,
            min_val,
            max_val,
            zero_transparent: is_overlay,
            hide_below_min: false,
        }
    }

    fn reload(&mut self) -> Result<(), String> {
        let new_vol = NiftiVolume::load(&self.volume.path)?;
        self.stamp = FileStamp::capture(&new_vol.path);
        self.volume = new_vol;
        self.file_changed = false;
        Ok(())
    }

    #[inline]
    fn effective_colormap(&self) -> Colormap {
        if self.grayscale {
            Colormap::Grayscale
        } else {
            self.colormap
        }
    }

    #[inline]
    fn map_value(&self, v: f32) -> Option<[u8; 3]> {
        if !v.is_finite() {
            return None;
        }
        if self.zero_transparent && v == 0.0 {
            return None;
        }
        if self.hide_below_min && v < self.min_val {
            return None;
        }
        let denom = self.max_val - self.min_val;
        let t = if denom.abs() < 1e-12 {
            0.5
        } else {
            (v - self.min_val) / denom
        };
        Some(self.effective_colormap().map(t, self.invert_colormap))
    }
}

pub struct NiiViewerApp {
    layers: Vec<ImageLayer>, // index 0 = base, 1.. = overlays
    selected_layer: usize,
    cursor: [usize; 3],
    vol_idx: usize,
    dim5_idx: usize,
    layout: ViewLayout,
    show_crosshairs: bool,
    show_header: bool,
    header_layer_idx: usize,
    yoke: YokeSync,
    status_error: Option<String>,

    // 4D/5D playback & curve scroll accumulators
    playing_4d: bool,
    last_4d_step: Instant,
    fps_4d: f32,
    scroll_accum_4d: f32,
    scroll_accum_5d: f32,

    // File watch timer
    last_watch_check: Instant,

    // Cached textures
    dirty: bool,
    title_dirty: bool,
    axial_tex: Option<TextureHandle>,
    coronal_tex: Option<TextureHandle>,
    sagittal_tex: Option<TextureHandle>,
    colorbar_tex: Option<TextureHandle>,
    colorbar_key: Option<(Colormap, bool)>,
}

impl NiiViewerApp {
    pub fn new(initial_files: Vec<PathBuf>) -> Self {
        let mut app = Self {
            layers: Vec::new(),
            selected_layer: 0,
            cursor: [0, 0, 0],
            vol_idx: 0,
            dim5_idx: 0,
            layout: ViewLayout::Orthogonal,
            show_crosshairs: true,
            show_header: false,
            header_layer_idx: 0,
            yoke: YokeSync::new(),
            status_error: None,
            playing_4d: false,
            last_4d_step: Instant::now(),
            fps_4d: 5.0,
            scroll_accum_4d: 0.0,
            scroll_accum_5d: 0.0,
            last_watch_check: Instant::now(),
            dirty: true,
            title_dirty: true,
            axial_tex: None,
            coronal_tex: None,
            sagittal_tex: None,
            colorbar_tex: None,
            colorbar_key: None,
        };

        for (i, path) in initial_files.into_iter().enumerate() {
            if i == 0 {
                app.open_base(&path);
            } else {
                app.add_overlay(&path);
            }
        }
        app
    }

    fn open_base(&mut self, path: &Path) {
        match NiftiVolume::load(path) {
            Ok(vol) => {
                let dims = vol.dims;
                let layer = ImageLayer::new(vol, false, 0);
                if self.layers.is_empty() {
                    self.layers.push(layer);
                } else {
                    self.layers[0] = layer;
                }
                self.selected_layer = 0;
                self.cursor = [dims[0] / 2, dims[1] / 2, dims[2] / 2];
                self.vol_idx = 0;
                self.dim5_idx = 0;
                self.status_error = None;
                self.dirty = true;
                self.title_dirty = true;
                self.publish_yoke();
            }
            Err(e) => {
                self.status_error = Some(e);
            }
        }
    }

    fn add_overlay(&mut self, path: &Path) {
        if self.layers.is_empty() {
            self.open_base(path);
            return;
        }
        match NiftiVolume::load(path) {
            Ok(vol) => {
                let ov_idx = self.layers.len().saturating_sub(1);
                let layer = ImageLayer::new(vol, true, ov_idx);
                self.layers.push(layer);
                self.selected_layer = self.layers.len() - 1;
                self.status_error = None;
                self.dirty = true;
                self.title_dirty = true;
            }
            Err(e) => {
                self.status_error = Some(e);
            }
        }
    }

    fn max_nt(&self) -> usize {
        self.layers
            .iter()
            .map(|l| l.volume.dims[3])
            .max()
            .unwrap_or(1)
    }

    fn max_nu(&self) -> usize {
        self.layers
            .iter()
            .map(|l| l.volume.dims[4])
            .max()
            .unwrap_or(1)
    }

    fn any_file_changed(&self) -> bool {
        self.layers.iter().any(|l| l.file_changed)
    }

    fn changed_file_names(&self) -> Vec<String> {
        self.layers
            .iter()
            .filter(|l| l.file_changed)
            .map(|l| l.volume.file_name())
            .collect()
    }

    fn reload_changed_or_all(&mut self, only_changed: bool) {
        let mut errors = Vec::new();
        for layer in &mut self.layers {
            if !only_changed || layer.file_changed {
                if let Err(e) = layer.reload() {
                    errors.push(e);
                }
            }
        }
        if let Some(base) = self.layers.first() {
            let d = base.volume.dims;
            self.cursor[0] = self.cursor[0].min(d[0].saturating_sub(1));
            self.cursor[1] = self.cursor[1].min(d[1].saturating_sub(1));
            self.cursor[2] = self.cursor[2].min(d[2].saturating_sub(1));
        }
        let max_t = self.max_nt();
        if self.vol_idx >= max_t {
            self.vol_idx = max_t.saturating_sub(1);
        }
        let max_u = self.max_nu();
        if self.dim5_idx >= max_u {
            self.dim5_idx = max_u.saturating_sub(1);
        }
        self.status_error = if errors.is_empty() {
            None
        } else {
            Some(errors.join(" | "))
        };
        self.dirty = true;
        self.title_dirty = true;
    }

    fn check_file_changes(&mut self) {
        if self.layers.is_empty() || self.last_watch_check.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_watch_check = Instant::now();
        for layer in &mut self.layers {
            if let Some(stamp) = &layer.stamp {
                if stamp.has_changed(&layer.volume.path) {
                    layer.file_changed = true;
                }
            }
        }
    }

    fn publish_yoke(&mut self) {
        if let Some(base) = self.layers.first() {
            let world = base.volume.voxel_to_world(
                self.cursor[0] as f64,
                self.cursor[1] as f64,
                self.cursor[2] as f64,
            );
            self.yoke.publish(world, self.vol_idx, self.dim5_idx);
        }
    }

    fn poll_yoke(&mut self) {
        if let Some(state) = self.yoke.poll() {
            if let Some(base) = self.layers.first() {
                let vox = base.volume.world_to_voxel(
                    state.world_mm[0],
                    state.world_mm[1],
                    state.world_mm[2],
                );
                let d = base.volume.dims;
                let nx = (vox[0].round() as isize).clamp(0, d[0].saturating_sub(1) as isize) as usize;
                let ny = (vox[1].round() as isize).clamp(0, d[1].saturating_sub(1) as isize) as usize;
                let nz = (vox[2].round() as isize).clamp(0, d[2].saturating_sub(1) as isize) as usize;
                let max_t = self.max_nt();
                let max_u = self.max_nu();
                let nt = state.vol_idx.min(max_t.saturating_sub(1));
                let nu = state.dim5_idx.min(max_u.saturating_sub(1));

                if self.cursor != [nx, ny, nz] || self.vol_idx != nt || self.dim5_idx != nu {
                    self.cursor = [nx, ny, nz];
                    self.vol_idx = nt;
                    self.dim5_idx = nu;
                    self.dirty = true;
                    self.title_dirty = true;
                }
            }
        }

        if let Some((min_val, max_val)) = self.yoke.poll_range() {
            if let Some(layer) = self.layers.get_mut(self.selected_layer) {
                if (layer.min_val - min_val).abs() > 1e-9 || (layer.max_val - max_val).abs() > 1e-9
                {
                    layer.min_val = min_val;
                    layer.max_val = max_val;
                    self.dirty = true;
                }
            }
        }
    }

    fn build_title(&self) -> String {
        let Some(base) = self.layers.first() else {
            return format!("RuNii v{} — No file loaded", crate::APP_VERSION);
        };
        let [x, y, z] = self.cursor;
        let t = self.vol_idx.min(base.volume.dims[3].saturating_sub(1));
        let u = self.dim5_idx.min(base.volume.dims[4].saturating_sub(1));
        let val = base.volume.get(x, y, z, t, u);
        let world = base.volume.voxel_to_world(x as f64, y as f64, z as f64);

        let max_t = self.max_nt();
        let max_u = self.max_nu();
        let dim_info = match (max_t > 1, max_u > 1) {
            (true, true) => format!(
                " d4={}/{} d5={}/{}",
                self.vol_idx,
                max_t.saturating_sub(1),
                self.dim5_idx,
                max_u.saturating_sub(1)
            ),
            (true, false) => format!(" t={}/{}", self.vol_idx, max_t.saturating_sub(1)),
            (false, true) => format!(" d5={}/{}", self.dim5_idx, max_u.saturating_sub(1)),
            (false, false) => String::new(),
        };

        let mut title = format!(
            "RuNii — {} | Voxel: [{}, {}, {}]{} | World: ({:.1}, {:.1}, {:.1}) mm | Val: {:.4}",
            base.volume.file_name(),
            x,
            y,
            z,
            dim_info,
            world[0],
            world[1],
            world[2],
            val
        );

        // Append active overlay value if an overlay is loaded and visible
        for (idx, ov) in self.layers.iter().enumerate().skip(1) {
            if !ov.visible {
                continue;
            }
            if let Some(ov_val) = ov.volume.sample_world_nearest(
                world[0],
                world[1],
                world[2],
                self.vol_idx,
                self.dim5_idx,
            ) {
                title.push_str(&format!(" | Ov{}: {:.4}", idx, ov_val));
            }
        }
        title
    }

    fn rebuild_textures(&mut self, ctx: &egui::Context) {
        if self.layers.is_empty() {
            self.axial_tex = None;
            self.coronal_tex = None;
            self.sagittal_tex = None;
            self.dirty = false;
            return;
        }

        let axial_img = self.render_slice(SlicePlane::Axial);
        let coronal_img = self.render_slice(SlicePlane::Coronal);
        let sagittal_img = self.render_slice(SlicePlane::Sagittal);

        let opts = TextureOptions::NEAREST;
        self.axial_tex = Some(ctx.load_texture("axial", axial_img, opts));
        self.coronal_tex = Some(ctx.load_texture("coronal", coronal_img, opts));
        self.sagittal_tex = Some(ctx.load_texture("sagittal", sagittal_img, opts));
        self.dirty = false;
    }

    /// Return (horiz_anat, vert_anat, depth_anat) for a slice plane in RAS+ anatomical space:
    /// 0 = L->R (+X), 1 = P->A (+Y), 2 = I->S (+Z).
    fn plane_anat_axes(plane: SlicePlane) -> (usize, usize, usize) {
        match plane {
            SlicePlane::Axial => (0, 1, 2),    // horiz: L->R, vert: P->A, slice: I->S
            SlicePlane::Coronal => (0, 2, 1),  // horiz: L->R, vert: I->S, slice: P->A
            SlicePlane::Sagittal => (1, 2, 0), // horiz: P->A, vert: I->S, slice: L->R
        }
    }

    fn render_slice(&self, plane: SlicePlane) -> ColorImage {
        let base = &self.layers[0];
        let dims = base.volume.dims;
        let anat = base.volume.anat;
        let t_base = self.vol_idx.min(dims[3].saturating_sub(1));
        let u_base = self.dim5_idx.min(dims[4].saturating_sub(1));

        let (h_anat, v_anat, d_anat) = Self::plane_anat_axes(plane);
        let va_h = anat.vox_axis[h_anat];
        let va_v = anat.vox_axis[v_anat];
        let va_d = anat.vox_axis[d_anat];
        let width = dims[va_h];
        let height = dims[va_v];
        let d_vox = self.cursor[va_d];

        // Precompute same-grid flags for overlays
        let same_grid: Vec<bool> = self
            .layers
            .iter()
            .skip(1)
            .map(|ov| ov.volume.same_grid_as(&base.volume))
            .collect();

        let mut pixels = vec![Color32::BLACK; width * height];

        for row in 0..height {
            let s_v = height - 1 - row;
            let v_vox = anat.anat_to_vox(v_anat, s_v, height);
            for col in 0..width {
                let h_vox = anat.anat_to_vox(h_anat, col, width);
                let mut vox = [0usize; 3];
                vox[va_h] = h_vox;
                vox[va_v] = v_vox;
                vox[va_d] = d_vox;
                let [x, y, z] = vox;

                let mut rgb = [0u8; 3];
                if base.visible {
                    let v = base.volume.get(x, y, z, t_base, u_base);
                    if let Some(c) = base.map_value(v) {
                        rgb = c;
                    }
                }

                // Composite overlays
                let mut world_cache: Option<[f64; 3]> = None;
                for (i, ov) in self.layers.iter().enumerate().skip(1) {
                    if !ov.visible || ov.opacity <= 0.0 {
                        continue;
                    }
                    let ov_val = if same_grid[i - 1] {
                        let t_ov = self.vol_idx.min(ov.volume.dims[3].saturating_sub(1));
                        let u_ov = self.dim5_idx.min(ov.volume.dims[4].saturating_sub(1));
                        Some(ov.volume.get(x, y, z, t_ov, u_ov))
                    } else {
                        let w = *world_cache
                            .get_or_insert_with(|| base.volume.voxel_to_world(x as f64, y as f64, z as f64));
                        ov.volume
                            .sample_world_nearest(w[0], w[1], w[2], self.vol_idx, self.dim5_idx)
                    };

                    if let Some(v) = ov_val {
                        if let Some(c) = ov.map_value(v) {
                            let a = ov.opacity.clamp(0.0, 1.0);
                            let inv_a = 1.0 - a;
                            rgb[0] = (rgb[0] as f32 * inv_a + c[0] as f32 * a).round() as u8;
                            rgb[1] = (rgb[1] as f32 * inv_a + c[1] as f32 * a).round() as u8;
                            rgb[2] = (rgb[2] as f32 * inv_a + c[2] as f32 * a).round() as u8;
                        }
                    }
                }

                pixels[row * width + col] = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            }
        }

        ColorImage {
            size: [width, height],
            pixels,
        }
    }

    fn ensure_colorbar_texture(&mut self, ctx: &egui::Context, cmap: Colormap, invert: bool) {
        let key = (cmap, invert);
        if self.colorbar_key == Some(key) && self.colorbar_tex.is_some() {
            return;
        }
        let w = 256usize;
        let h = 1usize;
        let mut pixels = Vec::with_capacity(w * h);
        for i in 0..w {
            let t = i as f32 / (w - 1) as f32;
            let c = cmap.map(t, invert);
            pixels.push(Color32::from_rgb(c[0], c[1], c[2]));
        }
        let img = ColorImage {
            size: [w, h],
            pixels,
        };
        self.colorbar_tex = Some(ctx.load_texture("colorbar", img, TextureOptions::LINEAR));
        self.colorbar_key = Some(key);
    }

    fn draw_slice_pane(&mut self, ui: &mut egui::Ui, plane: SlicePlane) {
        let Some(base) = self.layers.first() else {
            return;
        };
        let dims = base.volume.dims;
        let pixdim = base.volume.pixdim;
        let anat = base.volume.anat;

        let (h_anat, v_anat, d_anat) = Self::plane_anat_axes(plane);
        let va_h = anat.vox_axis[h_anat];
        let va_v = anat.vox_axis[v_anat];
        let va_d = anat.vox_axis[d_anat];
        let w = dims[va_h];
        let h = dims[va_v];
        let d_len = dims[va_d];

        let cur_s_h = anat.vox_to_anat(h_anat, self.cursor[va_h], w);
        let cur_s_v = anat.vox_to_anat(v_anat, self.cursor[va_v], h);
        let cur_s_d = anat.vox_to_anat(d_anat, self.cursor[va_d], d_len);

        let phys_aspect = (w as f32 * pixdim[va_h]) / (h as f32 * pixdim[va_v]).max(1e-3);
        let cross_u = (cur_s_h as f32 + 0.5) / w as f32;
        let cross_v = 1.0 - (cur_s_v as f32 + 0.5) / h as f32;

        let (tex_id, slice_label, top_lbl, bot_lbl, left_lbl, right_lbl) = match plane {
            SlicePlane::Axial => (
                self.axial_tex.as_ref().map(|t| t.id()),
                format!("Axial  I-S = {} / {}", cur_s_d, d_len.saturating_sub(1)),
                "A",
                "P",
                "L",
                "R",
            ),
            SlicePlane::Coronal => (
                self.coronal_tex.as_ref().map(|t| t.id()),
                format!("Coronal  P-A = {} / {}", cur_s_d, d_len.saturating_sub(1)),
                "S",
                "I",
                "L",
                "R",
            ),
            SlicePlane::Sagittal => (
                self.sagittal_tex.as_ref().map(|t| t.id()),
                format!("Sagittal  L-R = {} / {}", cur_s_d, d_len.saturating_sub(1)),
                "S",
                "I",
                "P",
                "A",
            ),
        };

        let avail = ui.available_size();
        let (outer_rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        let painter = ui.painter_at(outer_rect);

        // Dark background + subtle border
        painter.rect_filled(outer_rect, 2.0, Color32::from_rgb(14, 16, 20));
        painter.rect_stroke(
            outer_rect,
            2.0,
            Stroke::new(1.0_f32, Color32::from_rgb(45, 50, 60)),
            egui::StrokeKind::Inside,
        );

        // Compute centered image rect filling the panel while preserving physical aspect ratio
        let inner_w = outer_rect.width().max(16.0);
        let inner_h = outer_rect.height().max(16.0);
        let (img_w, img_h) = if inner_w / inner_h > phys_aspect {
            (inner_h * phys_aspect, inner_h)
        } else {
            (inner_w, inner_w / phys_aspect.max(1e-3))
        };
        let img_rect = Rect::from_center_size(outer_rect.center(), Vec2::new(img_w, img_h));

        if let Some(tid) = tex_id {
            painter.image(
                tid,
                img_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        // Crosshairs
        if self.show_crosshairs {
            let cx_px = img_rect.left() + cross_u * img_rect.width();
            let cy_px = img_rect.top() + cross_v * img_rect.height();
            let cross_color = Color32::from_rgba_unmultiplied(0, 220, 255, 190);
            let stroke = Stroke::new(1.0_f32, cross_color);
            painter.line_segment(
                [Pos2::new(img_rect.left(), cy_px), Pos2::new(img_rect.right(), cy_px)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(cx_px, img_rect.top()), Pos2::new(cx_px, img_rect.bottom())],
                stroke,
            );
        }

        // Slice label and bold white orientation markers
        let label_font = egui::FontId::proportional(12.0);
        painter.text(
            Pos2::new(outer_rect.left() + 6.0, outer_rect.top() + 4.0),
            egui::Align2::LEFT_TOP,
            slice_label,
            label_font,
            Color32::from_rgb(200, 210, 225),
        );

        let orient_font = egui::FontId::proportional(14.0);
        let draw_bold_orient = |pos: Pos2, align: egui::Align2, text: &str| {
            // Subtle dark shadow for contrast on bright slices, plus faux-bold white stroke
            painter.text(
                pos + Vec2::new(1.0, 1.0),
                align,
                text,
                orient_font.clone(),
                Color32::from_rgba_unmultiplied(0, 0, 0, 200),
            );
            painter.text(pos, align, text, orient_font.clone(), Color32::WHITE);
            painter.text(
                pos + Vec2::new(0.8, 0.0),
                align,
                text,
                orient_font.clone(),
                Color32::WHITE,
            );
        };
        draw_bold_orient(
            Pos2::new(outer_rect.center().x, outer_rect.top() + 4.0),
            egui::Align2::CENTER_TOP,
            top_lbl,
        );
        draw_bold_orient(
            Pos2::new(outer_rect.center().x, outer_rect.bottom() - 4.0),
            egui::Align2::CENTER_BOTTOM,
            bot_lbl,
        );
        draw_bold_orient(
            Pos2::new(outer_rect.left() + 6.0, outer_rect.center().y),
            egui::Align2::LEFT_CENTER,
            left_lbl,
        );
        draw_bold_orient(
            Pos2::new(outer_rect.right() - 6.0, outer_rect.center().y),
            egui::Align2::RIGHT_CENTER,
            right_lbl,
        );

        // Handle click / drag to move crosshair
        let mut cursor_changed = false;
        if response.clicked() || response.dragged() {
            if let Some(pos) = response.interact_pointer_pos() {
                if img_rect.width() > 1.0 && img_rect.height() > 1.0 {
                    let u = ((pos.x - img_rect.left()) / img_rect.width()).clamp(0.0, 0.99999);
                    let v = ((pos.y - img_rect.top()) / img_rect.height()).clamp(0.0, 0.99999);
                    let s_h = (u * w as f32) as usize;
                    let s_v = ((1.0 - v) * h as f32) as usize;
                    let mut new_cursor = self.cursor;
                    new_cursor[va_h] = anat.anat_to_vox(h_anat, s_h, w);
                    new_cursor[va_v] = anat.anat_to_vox(v_anat, s_v, h);
                    if new_cursor != self.cursor {
                        self.cursor = new_cursor;
                        cursor_changed = true;
                    }
                }
            }
        }

        // Handle scroll wheel over this pane
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 1.0 {
                let delta: isize = if scroll > 0.0 { 1 } else { -1 };
                let next_s_d = (cur_s_d as isize + delta)
                    .clamp(0, d_len.saturating_sub(1) as isize) as usize;
                let next_vox = anat.anat_to_vox(d_anat, next_s_d, d_len);
                if next_vox != self.cursor[va_d] {
                    self.cursor[va_d] = next_vox;
                    cursor_changed = true;
                }
            }
        }

        if cursor_changed {
            self.dirty = true;
            self.title_dirty = true;
            self.publish_yoke();
        }
    }

    fn draw_dim_curve(
        ui: &mut egui::Ui,
        size: Vec2,
        vals: &[f32],
        cur_idx: usize,
        title: &str,
        axis_label: &str,
        curve_color: Color32,
        scroll_accum: &mut f32,
    ) -> Option<usize> {
        let n = vals.len();
        if n <= 1 {
            return None;
        }

        let mut vmin = f32::INFINITY;
        let mut vmax = f32::NEG_INFINITY;
        for &v in vals {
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
        if (vmax - vmin).abs() < 1e-9 {
            vmin -= 0.5;
            vmax += 0.5;
        } else {
            let pad_y = (vmax - vmin) * 0.06;
            vmin -= pad_y;
            vmax += pad_y;
        }

        let (outer_rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(outer_rect);

        painter.rect_filled(outer_rect, 4.0, Color32::from_rgb(14, 16, 20));
        painter.rect_stroke(
            outer_rect,
            4.0,
            Stroke::new(1.0_f32, Color32::from_rgb(45, 50, 60)),
            egui::StrokeKind::Inside,
        );

        let cur = cur_idx.min(n.saturating_sub(1));
        let cur_val = vals.get(cur).copied().unwrap_or(f32::NAN);

        let title_font = egui::FontId::proportional(11.5);
        let axis_font = egui::FontId::monospace(10.0);
        painter.text(
            Pos2::new(outer_rect.left() + 8.0, outer_rect.top() + 4.0),
            egui::Align2::LEFT_TOP,
            title,
            title_font,
            Color32::from_rgb(200, 210, 225),
        );

        let pad_left = 54.0;
        let pad_right = 14.0;
        let pad_top = 22.0;
        let pad_bottom = 20.0;
        let plot_rect = Rect::from_min_max(
            Pos2::new(outer_rect.left() + pad_left, outer_rect.top() + pad_top),
            Pos2::new(
                (outer_rect.right() - pad_right).max(outer_rect.left() + pad_left + 10.0),
                (outer_rect.bottom() - pad_bottom).max(outer_rect.top() + pad_top + 10.0),
            ),
        );

        // Plot background & horizontal gridlines
        painter.rect_filled(plot_rect, 2.0, Color32::from_rgb(20, 24, 31));
        let grid_stroke = Stroke::new(1.0_f32, Color32::from_rgb(38, 44, 56));
        let axis_color = Color32::from_rgb(150, 162, 180);

        for i in 0..=4 {
            let frac = i as f32 / 4.0;
            let y = plot_rect.bottom() - frac * plot_rect.height();
            painter.line_segment(
                [Pos2::new(plot_rect.left(), y), Pos2::new(plot_rect.right(), y)],
                grid_stroke,
            );
            if i == 0 || i == 2 || i == 4 {
                let tick_val = vmin + frac * (vmax - vmin);
                painter.text(
                    Pos2::new(plot_rect.left() - 5.0, y),
                    egui::Align2::RIGHT_CENTER,
                    format!("{:.2}", tick_val),
                    axis_font.clone(),
                    axis_color,
                );
            }
        }

        // X-axis labels
        painter.text(
            Pos2::new(plot_rect.left(), plot_rect.bottom() + 3.0),
            egui::Align2::LEFT_TOP,
            "0",
            axis_font.clone(),
            axis_color,
        );
        painter.text(
            Pos2::new(plot_rect.center().x, plot_rect.bottom() + 3.0),
            egui::Align2::CENTER_TOP,
            format!("{} ({})", axis_label, (n - 1) / 2),
            axis_font.clone(),
            axis_color,
        );
        painter.text(
            Pos2::new(plot_rect.right(), plot_rect.bottom() + 3.0),
            egui::Align2::RIGHT_TOP,
            format!("{}", n - 1),
            axis_font,
            axis_color,
        );

        let denom_n = (n.saturating_sub(1)).max(1) as f32;
        let denom_v = (vmax - vmin).max(1e-9);
        let to_pos = |idx: usize, v: f32| -> Pos2 {
            let fx = idx as f32 / denom_n;
            let fy = ((v - vmin) / denom_v).clamp(0.0, 1.0);
            Pos2::new(
                plot_rect.left() + fx * plot_rect.width(),
                plot_rect.bottom() - fy * plot_rect.height(),
            )
        };

        // Curve polyline
        let mut pts: Vec<Pos2> = Vec::with_capacity(n);
        for (idx, &v) in vals.iter().enumerate() {
            if v.is_finite() {
                pts.push(to_pos(idx, v));
            } else if pts.len() >= 2 {
                painter.add(egui::Shape::line(
                    std::mem::take(&mut pts),
                    Stroke::new(1.8_f32, curve_color),
                ));
            } else {
                pts.clear();
            }
        }
        if pts.len() >= 2 {
            painter.add(egui::Shape::line(pts, Stroke::new(1.8_f32, curve_color)));
        }

        // Current index vertical indicator + dot
        let cur_x = plot_rect.left() + (cur as f32 / denom_n) * plot_rect.width();
        painter.line_segment(
            [
                Pos2::new(cur_x, plot_rect.top()),
                Pos2::new(cur_x, plot_rect.bottom()),
            ],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 200, 60, 180)),
        );
        if cur_val.is_finite() {
            let dot = to_pos(cur, cur_val);
            painter.circle_filled(dot, 4.0, Color32::from_rgb(255, 210, 60));
        }

        let mut new_idx: Option<usize> = None;

        // Click or drag on the plot to scrub index
        if response.clicked() || response.dragged() {
            if let Some(pos) = response.interact_pointer_pos() {
                if plot_rect.width() > 1.0 {
                    let fx = ((pos.x - plot_rect.left()) / plot_rect.width()).clamp(0.0, 1.0);
                    let picked = ((fx * denom_n).round() as usize).min(n.saturating_sub(1));
                    if picked != cur_idx {
                        new_idx = Some(picked);
                    }
                }
            }
        }

        // Handle scroll wheel over this curve panel (1 wheel notch = 1 step)
        if response.hovered() {
            let raw_scroll = ui.input(|i| i.raw_scroll_delta.y);
            let mut delta: isize = 0;
            if raw_scroll.abs() >= 15.0 {
                delta = if raw_scroll > 0.0 { 1 } else { -1 };
                *scroll_accum = 0.0;
            } else if raw_scroll.abs() > 0.0 {
                *scroll_accum += raw_scroll;
                const THRESHOLD: f32 = 25.0;
                if scroll_accum.abs() >= THRESHOLD {
                    delta = if *scroll_accum > 0.0 { 1 } else { -1 };
                    *scroll_accum = 0.0;
                }
            }
            if delta != 0 {
                let next = (cur_idx as isize + delta)
                    .clamp(0, n.saturating_sub(1) as isize) as usize;
                if next != cur_idx {
                    new_idx = Some(next);
                }
            }
        } else {
            *scroll_accum = 0.0;
        }

        new_idx
    }

    fn draw_summary_quadrant(&mut self, ui: &mut egui::Ui) {
        // Only display evolution curves when a 4D or 5D NIfTI is loaded;
        // otherwise leave the bottom-right quadrant empty.
        if (self.max_nt() <= 1 && self.max_nu() <= 1) || self.layers.is_empty() {
            return;
        }

        // Choose selected layer if it is 4D/5D, otherwise the first 4D/5D layer.
        let is_nd = |l: &ImageLayer| l.volume.dims[3] > 1 || l.volume.dims[4] > 1;
        let layer_idx = if self.layers.get(self.selected_layer).is_some_and(is_nd) {
            self.selected_layer
        } else if let Some(idx) = self.layers.iter().position(is_nd) {
            idx
        } else {
            return;
        };

        let [cx, cy, cz] = self.cursor;
        let world = self.layers[0]
            .volume
            .voxel_to_world(cx as f64, cy as f64, cz as f64);
        let layer_vol = &self.layers[layer_idx].volume;
        let nt = layer_vol.dims[3];
        let nu = layer_vol.dims[4];
        let has_4d = nt > 1;
        let has_5d = nu > 1;
        let cur_t = self.vol_idx.min(nt.saturating_sub(1));
        let cur_u = self.dim5_idx.min(nu.saturating_sub(1));

        let vals_4d: Vec<f32> = if has_4d {
            (0..nt)
                .map(|t| {
                    if layer_idx == 0 {
                        layer_vol.get(cx, cy, cz, t, cur_u)
                    } else {
                        layer_vol
                            .sample_world_nearest(world[0], world[1], world[2], t, cur_u)
                            .unwrap_or(f32::NAN)
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

        let vals_5d: Vec<f32> = if has_5d {
            (0..nu)
                .map(|u| {
                    if layer_idx == 0 {
                        layer_vol.get(cx, cy, cz, cur_t, u)
                    } else {
                        layer_vol
                            .sample_world_nearest(world[0], world[1], world[2], cur_t, u)
                            .unwrap_or(f32::NAN)
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

        let avail = ui.available_size();
        let mut changed = false;

        if has_4d && has_5d {
            let gap = 6.0;
            let row_h = ((avail.y - gap) * 0.5).max(40.0);
            let row_size = Vec2::new(avail.x, row_h);

            let title_4d = format!("Dim4: {} / {}", cur_t, nt.saturating_sub(1));
            let title_5d = format!("Dim5: {} / {}", cur_u, nu.saturating_sub(1));

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = gap;
                if let Some(new_t) = Self::draw_dim_curve(
                    ui,
                    row_size,
                    &vals_4d,
                    self.vol_idx,
                    &title_4d,
                    "d4",
                    Color32::from_rgb(80, 210, 255),
                    &mut self.scroll_accum_4d,
                ) {
                    self.vol_idx = new_t;
                    changed = true;
                }
                if let Some(new_u) = Self::draw_dim_curve(
                    ui,
                    row_size,
                    &vals_5d,
                    self.dim5_idx,
                    &title_5d,
                    "d5",
                    Color32::from_rgb(120, 235, 150),
                    &mut self.scroll_accum_5d,
                ) {
                    self.dim5_idx = new_u;
                    changed = true;
                }
            });
        } else if has_4d {
            let title = format!("Dim4: {} / {}", cur_t, nt.saturating_sub(1));
            if let Some(new_t) = Self::draw_dim_curve(
                ui,
                avail,
                &vals_4d,
                self.vol_idx,
                &title,
                "d4",
                Color32::from_rgb(80, 210, 255),
                &mut self.scroll_accum_4d,
            ) {
                self.vol_idx = new_t;
                changed = true;
            }
        } else if has_5d {
            let title = format!("Dim5: {} / {}", cur_u, nu.saturating_sub(1));
            if let Some(new_u) = Self::draw_dim_curve(
                ui,
                avail,
                &vals_5d,
                self.dim5_idx,
                &title,
                "d5",
                Color32::from_rgb(120, 235, 150),
                &mut self.scroll_accum_5d,
            ) {
                self.dim5_idx = new_u;
                changed = true;
            }
        }

        if changed {
            self.dirty = true;
            self.title_dirty = true;
            self.publish_yoke();
        }
    }

    fn draw_header_window(&mut self, ctx: &egui::Context) {
        if !self.show_header || self.layers.is_empty() {
            return;
        }
        if self.header_layer_idx >= self.layers.len() {
            self.header_layer_idx = 0;
        }
        let mut open = self.show_header;
        egui::Window::new("NIfTI Header")
            .open(&mut open)
            .default_width(520.0)
            .default_height(520.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Layer:");
                    let current_name = self.layers[self.header_layer_idx].volume.file_name();
                    egui::ComboBox::from_id_salt("header_layer_select")
                        .selected_text(current_name)
                        .show_ui(ui, |ui| {
                            for (i, l) in self.layers.iter().enumerate() {
                                let prefix = if i == 0 { "Base: " } else { "Overlay: " };
                                ui.selectable_value(
                                    &mut self.header_layer_idx,
                                    i,
                                    format!("{}{}", prefix, l.volume.file_name()),
                                );
                            }
                        });
                });
                ui.separator();

                let vol = &self.layers[self.header_layer_idx].volume;
                let h = &vol.header;

                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("nifti_header_grid")
                        .num_columns(2)
                        .striped(true)
                        .spacing([14.0, 4.0])
                        .show(ui, |ui| {
                            let mut row = |k: &str, v: String| {
                                ui.strong(k);
                                ui.monospace(v);
                                ui.end_row();
                            };

                            row("File Path", vol.path.to_string_lossy().to_string());
                            row("Magic", format!("{} ({})", h.magic, if h.big_endian { "Big-Endian" } else { "Little-Endian" }));
                            row("sizeof_hdr", h.sizeof_hdr.to_string());
                            row("dim", format!("{:?}", h.dim));
                            row("Volume Shape", format!("{} × {} × {} × {}", vol.dims[0], vol.dims[1], vol.dims[2], vol.dims[3]));
                            row("pixdim", format!("[{:.3}, {:.3}, {:.3}, {:.3}, {:.3}]", h.pixdim[0], h.pixdim[1], h.pixdim[2], h.pixdim[3], h.pixdim[4]));
                            row("Datatype", format!("{} (code {}, {} bitpix)", h.datatype_name(), h.datatype, h.bitpix));
                            row("vox_offset", format!("{}", h.vox_offset));
                            row("scl_slope / scl_inter", format!("{} / {}", h.scl_slope, h.scl_inter));
                            row("cal_min / cal_max", format!("{} / {}", h.cal_min, h.cal_max));
                            row("Data Min / Max", format!("{:.5} / {:.5}", vol.data_min, vol.data_max));
                            row("Units (spatial / time)", format!("{} / {}", h.spatial_units_name(), h.temporal_units_name()));
                            row("Slice timing", format!("code={} start={} end={} dur={} toffset={}", h.slice_code, h.slice_start, h.slice_end, h.slice_duration, h.toffset));
                            row("Intent", format!("code={} name='{}' p=({}, {}, {})", h.intent_code, h.intent_name, h.intent_p1, h.intent_p2, h.intent_p3));
                            row("descrip", h.descrip.clone());
                            row("aux_file", h.aux_file.clone());
                            row("qform_code", crate::nifti_io::NiftiHeader::xform_code_name(h.qform_code).to_string());
                            row("quatern (b,c,d)", format!("({:.5}, {:.5}, {:.5})", h.quatern_b, h.quatern_c, h.quatern_d));
                            row("qoffset (x,y,z)", format!("({:.3}, {:.3}, {:.3})", h.qoffset_x, h.qoffset_y, h.qoffset_z));
                            row("sform_code", crate::nifti_io::NiftiHeader::xform_code_name(h.sform_code).to_string());
                            row("srow_x", format!("[{:8.4}, {:8.4}, {:8.4}, {:8.4}]", h.srow_x[0], h.srow_x[1], h.srow_x[2], h.srow_x[3]));
                            row("srow_y", format!("[{:8.4}, {:8.4}, {:8.4}, {:8.4}]", h.srow_y[0], h.srow_y[1], h.srow_y[2], h.srow_y[3]));
                            row("srow_z", format!("[{:8.4}, {:8.4}, {:8.4}, {:8.4}]", h.srow_z[0], h.srow_z[1], h.srow_z[2], h.srow_z[3]));
                        });

                    ui.add_space(8.0);
                    ui.strong("Effective Voxel -> World Affine (4x4):");
                    for r in 0..4 {
                        let m = vol.affine[r];
                        ui.monospace(format!("[{:10.4}, {:10.4}, {:10.4}, {:10.4}]", m[0], m[1], m[2], m[3]));
                    }
                });
            });
        self.show_header = open;
    }

    fn pick_nifti_file() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("NIfTI files", &["nii", "gz"])
            .pick_file()
    }
}

impl eframe::App for NiiViewerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Handle drag-and-drop files
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        for p in dropped {
            if self.layers.is_empty() {
                self.open_base(&p);
            } else {
                self.open_base(&p);
            }
        }

        // File change polling
        self.check_file_changes();

        // Cross-instance Yoke polling
        self.poll_yoke();

        // 4D playback stepping
        let max_nt = self.max_nt();
        let max_nu = self.max_nu();
        if self.playing_4d && max_nt > 1 {
            let interval = Duration::from_secs_f32((1.0 / self.fps_4d.max(0.5)).max(0.02));
            if self.last_4d_step.elapsed() >= interval {
                self.last_4d_step = Instant::now();
                self.vol_idx = (self.vol_idx + 1) % max_nt;
                self.dirty = true;
                self.title_dirty = true;
                self.publish_yoke();
            }
        }

        // Keep background polling alive
        if self.yoke.enabled || self.playing_4d {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if !self.layers.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }

        if self.dirty {
            self.rebuild_textures(ctx);
        }
        if self.title_dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.build_title()));
            self.title_dirty = false;
        }

        // Top toolbar
        egui::TopBottomPanel::top("top_toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("📂 Open Base").clicked() {
                    if let Some(p) = Self::pick_nifti_file() {
                        self.open_base(&p);
                    }
                }

                if ui
                    .add_enabled(!self.layers.is_empty(), egui::Button::new("➕ Add Overlay"))
                    .clicked()
                {
                    if let Some(p) = Self::pick_nifti_file() {
                        self.add_overlay(&p);
                    }
                }

                ui.separator();

                // File Changed / Reload button
                if self.any_file_changed() {
                    let changed_list = self.changed_file_names().join(", ");
                    let btn = egui::Button::new(
                        egui::RichText::new("⚠ File Changed — Reload")
                            .color(Color32::BLACK)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(255, 190, 40));
                    if ui
                        .add(btn)
                        .on_hover_text(format!("Modified on disk: {}. Click to reload.", changed_list))
                        .clicked()
                    {
                        self.reload_changed_or_all(true);
                    }
                } else {
                    if ui
                        .add_enabled(!self.layers.is_empty(), egui::Button::new("⟳ Reload"))
                        .on_hover_text("Reload loaded NIfTI files from disk")
                        .clicked()
                    {
                        self.reload_changed_or_all(false);
                    }
                }

                ui.separator();

                // Yoke toggle
                let yoke_btn = if self.yoke.enabled {
                    egui::Button::new(
                        egui::RichText::new("🔗 Yoke: ON")
                            .color(Color32::WHITE)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(30, 120, 200))
                } else {
                    egui::Button::new("🔗 Yoke: OFF")
                };
                if ui
                    .add(yoke_btn)
                    .on_hover_text("Synchronize crosshair (world mm) & 4D volume across multiple RuNii instances")
                    .clicked()
                {
                    self.yoke.enabled = !self.yoke.enabled;
                    if self.yoke.enabled {
                        self.yoke.sync_token();
                        self.publish_yoke();
                    }
                }

                // Header button
                if ui
                    .add_enabled(
                        !self.layers.is_empty(),
                        egui::Button::new("📋 Show Header"),
                    )
                    .clicked()
                {
                    self.show_header = !self.show_header;
                }

                ui.separator();

                // View layout selector
                ui.label("View:");
                for mode in [
                    ViewLayout::Orthogonal,
                    ViewLayout::Axial,
                    ViewLayout::Coronal,
                    ViewLayout::Sagittal,
                ] {
                    if ui
                        .selectable_label(self.layout == mode, mode.label())
                        .clicked()
                    {
                        self.layout = mode;
                    }
                }

                ui.separator();
                ui.checkbox(&mut self.show_crosshairs, "Crosshairs");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(format!("v{}", crate::APP_VERSION));
                });
            });

            if let Some(err) = &self.status_error {
                ui.colored_label(Color32::from_rgb(255, 110, 110), format!("Error: {}", err));
            }
        });

        // Left side panel: Layers, Colormap, Value Range, 4D Controls
        egui::SidePanel::left("controls_panel")
            .default_width(270.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading("Layers");
                    ui.separator();

                    if self.layers.is_empty() {
                        ui.label("No NIfTI file loaded.");
                        ui.small("Click 'Open Base' or drag & drop a .nii / .nii.gz file.");
                        return;
                    }

                    let mut remove_idx: Option<usize> = None;
                    for i in 0..self.layers.len() {
                        let is_selected = self.selected_layer == i;
                        let tag = if i == 0 { "Base".to_string() } else { format!("Ov{}", i) };
                        let fname = self.layers[i].volume.file_name();
                        let changed = self.layers[i].file_changed;

                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut self.layers[i].visible, "").changed() {
                                self.dirty = true;
                                self.title_dirty = true;
                            }
                            let label_text = if changed {
                                format!("[{}] ⚠ {}", tag, fname)
                            } else {
                                format!("[{}] {}", tag, fname)
                            };
                            if ui.selectable_label(is_selected, label_text).clicked() {
                                self.selected_layer = i;
                            }
                            if i > 0 && ui.small_button("✕").on_hover_text("Remove overlay").clicked() {
                                remove_idx = Some(i);
                            }
                        });

                        if i > 0 {
                            ui.horizontal(|ui| {
                                ui.add_space(22.0);
                                if ui
                                    .add(
                                        egui::Slider::new(&mut self.layers[i].opacity, 0.0..=1.0)
                                            .text("Opacity"),
                                    )
                                    .changed()
                                {
                                    self.dirty = true;
                                }
                            });
                        }
                    }

                    if let Some(idx) = remove_idx {
                        self.layers.remove(idx);
                        if self.selected_layer >= self.layers.len() {
                            self.selected_layer = self.layers.len().saturating_sub(1);
                        }
                        self.dirty = true;
                        self.title_dirty = true;
                    }

                    ui.add_space(10.0);
                    ui.heading("Display Settings");
                    ui.separator();

                    let cur_vol_idx = self.vol_idx;
                    let cur_dim5_idx = self.dim5_idx;
                    let mut sync_range_vals: Option<(f32, f32)> = None;
                    if let Some(layer) = self.layers.get_mut(self.selected_layer) {
                        let is_overlay = self.selected_layer > 0;
                        let dmin = layer.volume.data_min;
                        let dmax = layer.volume.data_max;
                        let speed = ((dmax - dmin).abs() / 200.0).max(1e-4);

                        // Colormap selector
                        ui.label("Colormap:");
                        let mut changed = false;
                        egui::ComboBox::from_id_salt("colormap_combo")
                            .width(ui.available_width())
                            .selected_text(layer.colormap.name())
                            .show_ui(ui, |ui| {
                                for &cm in Colormap::ALL {
                                    if ui.selectable_value(&mut layer.colormap, cm, cm.name()).changed() {
                                        changed = true;
                                    }
                                }
                            });

                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut layer.invert_colormap, "Invert colormap").changed() {
                                changed = true;
                            }
                            if ui.checkbox(&mut layer.grayscale, "Grayscale").changed() {
                                changed = true;
                            }
                        });

                        // Opacity (especially useful for overlays)
                        if is_overlay {
                            ui.add_space(6.0);
                            if ui
                                .add(egui::Slider::new(&mut layer.opacity, 0.0..=1.0).text("Opacity"))
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(&mut layer.zero_transparent, "Transparent zeros")
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(&mut layer.hide_below_min, "Hide values < Min")
                                .changed()
                            {
                                changed = true;
                            }
                        }

                        // Value Range
                        ui.add_space(8.0);
                        ui.label("Value Range (Window):");
                        ui.horizontal(|ui| {
                            ui.label("Min:");
                            if ui
                                .add(egui::DragValue::new(&mut layer.min_val).speed(speed))
                                .changed()
                            {
                                changed = true;
                            }
                            ui.label("Max:");
                            if ui
                                .add(egui::DragValue::new(&mut layer.max_val).speed(speed))
                                .changed()
                            {
                                changed = true;
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("Auto (2–98%)").clicked() {
                                let (rmin, rmax) = layer
                                    .volume
                                    .volume_robust_range(cur_vol_idx, cur_dim5_idx);
                                layer.min_val = rmin;
                                layer.max_val = rmax;
                                changed = true;
                            }
                            if ui.small_button("Full").clicked() {
                                let (vmin, vmax) = layer
                                    .volume
                                    .volume_min_max(cur_vol_idx, cur_dim5_idx);
                                layer.min_val = vmin;
                                layer.max_val = vmax;
                                changed = true;
                            }
                            if ui
                                .small_button("Symmetric")
                                .on_hover_text("Center range around 0 (ideal for fieldmaps)")
                                .clicked()
                            {
                                let (rmin, rmax) = layer
                                    .volume
                                    .volume_robust_range(cur_vol_idx, cur_dim5_idx);
                                let m = rmin.abs().max(rmax.abs()).max(1e-6);
                                layer.min_val = -m;
                                layer.max_val = m;
                                changed = true;
                            }
                            if ui
                                .small_button("Synch")
                                .on_hover_text("Copy current Min/Max range to all other open RuNii instances")
                                .clicked()
                            {
                                sync_range_vals = Some((layer.min_val, layer.max_val));
                            }
                        });

                        ui.small(format!("Data range: [{:.4}, {:.4}]", dmin, dmax));

                        if changed {
                            self.dirty = true;
                        }
                    }
                    if let Some((min_v, max_v)) = sync_range_vals {
                        self.yoke.publish_range(min_v, max_v);
                    }

                    // Colorbar for currently selected layer
                    if let Some(layer) = self.layers.get(self.selected_layer) {
                        let cmap = layer.effective_colormap();
                        let inv = layer.invert_colormap;
                        let min_v = layer.min_val;
                        let max_v = layer.max_val;
                        ui.add_space(6.0);
                        self.ensure_colorbar_texture(ui.ctx(), cmap, inv);
                        if let Some(tex) = &self.colorbar_tex {
                            let bar_w = (ui.available_width() - 4.0).max(80.0);
                            ui.image((tex.id(), Vec2::new(bar_w, 14.0)));
                            ui.horizontal(|ui| {
                                ui.monospace(format!("{:.3}", min_v));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.monospace(format!("{:.3}", max_v));
                                });
                            });
                        }
                    }

                    // Slice sliders (anatomical L->R, P->A, I->S)
                    ui.add_space(10.0);
                    ui.heading("Slice Position");
                    ui.separator();
                    let dims = self.layers[0].volume.dims;
                    let anat = self.layers[0].volume.anat;
                    let mut c = self.cursor;
                    let mut c_changed = false;
                    let slider_specs = [
                        (0usize, "Sagittal (L-R)"),
                        (1usize, "Coronal (P-A)"),
                        (2usize, "Axial (I-S)"),
                    ];
                    for (anat_axis, label) in slider_specs {
                        let va = anat.vox_axis[anat_axis];
                        let len = dims[va];
                        let mut s = anat.vox_to_anat(anat_axis, c[va], len);
                        if ui
                            .add(egui::Slider::new(&mut s, 0..=len.saturating_sub(1)).text(label))
                            .changed()
                        {
                            c[va] = anat.anat_to_vox(anat_axis, s, len);
                            c_changed = true;
                        }
                    }
                    if c_changed {
                        self.cursor = c;
                        self.dirty = true;
                        self.title_dirty = true;
                        self.publish_yoke();
                    }

                    // 4D / 5D controls
                    if max_nt > 1 || max_nu > 1 {
                        ui.add_space(10.0);
                        ui.heading(if max_nu > 1 {
                            "4D / 5D Volume"
                        } else {
                            "4D Volume (Time)"
                        });
                        ui.separator();
                        let mut nd_changed = false;
                        if max_nt > 1 {
                            if ui
                                .add(
                                    egui::Slider::new(
                                        &mut self.vol_idx,
                                        0..=max_nt.saturating_sub(1),
                                    )
                                    .text(if max_nu > 1 { "Dim 4" } else { "t" }),
                                )
                                .changed()
                            {
                                nd_changed = true;
                            }
                            ui.horizontal(|ui| {
                                if ui.button("◀").clicked() && self.vol_idx > 0 {
                                    self.vol_idx -= 1;
                                    nd_changed = true;
                                }
                                let play_lbl = if self.playing_4d { "⏸ Pause" } else { "▶ Play" };
                                if ui.button(play_lbl).clicked() {
                                    self.playing_4d = !self.playing_4d;
                                    self.last_4d_step = Instant::now();
                                }
                                if ui.button("▶|").clicked() && self.vol_idx + 1 < max_nt {
                                    self.vol_idx += 1;
                                    nd_changed = true;
                                }
                            });
                            ui.add(egui::Slider::new(&mut self.fps_4d, 1.0..=30.0).text("FPS"));
                        }
                        if max_nu > 1 {
                            if ui
                                .add(
                                    egui::Slider::new(
                                        &mut self.dim5_idx,
                                        0..=max_nu.saturating_sub(1),
                                    )
                                    .text("Dim 5"),
                                )
                                .changed()
                            {
                                nd_changed = true;
                            }
                        }
                        if nd_changed {
                            self.dirty = true;
                            self.title_dirty = true;
                            self.publish_yoke();
                        }
                    }
                });
            });

        // Central viewing area
        let panel_frame = egui::Frame::central_panel(&ctx.style()).inner_margin(2.0);
        egui::CentralPanel::default()
            .frame(panel_frame)
            .show(ctx, |ui| {
                if self.layers.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(120.0);
                            ui.heading(format!("RuNii v{}", crate::APP_VERSION));
                            ui.label("Open a NIfTI file (.nii or .nii.gz) or drag & drop it here.");
                            ui.add_space(12.0);
                            if ui.button("📂 Open NIfTI File").clicked() {
                                if let Some(p) = Self::pick_nifti_file() {
                                    self.open_base(&p);
                                }
                            }
                        });
                    });
                    return;
                }

                match self.layout {
                    ViewLayout::Orthogonal => {
                        let avail = ui.available_size();
                        let gap = 2.0;
                        let half_w = ((avail.x - gap) * 0.5).max(80.0);
                        let half_h = ((avail.y - gap) * 0.5).max(80.0);

                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                ui.allocate_ui(Vec2::new(half_w, half_h), |ui| {
                                    self.draw_slice_pane(ui, SlicePlane::Coronal);
                                });
                                ui.add_space(gap);
                                ui.allocate_ui(Vec2::new(half_w, half_h), |ui| {
                                    self.draw_slice_pane(ui, SlicePlane::Sagittal);
                                });
                            });
                            ui.add_space(gap);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                ui.allocate_ui(Vec2::new(half_w, half_h), |ui| {
                                    self.draw_slice_pane(ui, SlicePlane::Axial);
                                });
                                ui.add_space(gap);
                                ui.allocate_ui(Vec2::new(half_w, half_h), |ui| {
                                    self.draw_summary_quadrant(ui);
                                });
                            });
                        });
                    }
                    ViewLayout::Axial => self.draw_slice_pane(ui, SlicePlane::Axial),
                    ViewLayout::Coronal => self.draw_slice_pane(ui, SlicePlane::Coronal),
                    ViewLayout::Sagittal => self.draw_slice_pane(ui, SlicePlane::Sagittal),
                }
            });

        // Header inspector window
        self.draw_header_window(ctx);
    }
}

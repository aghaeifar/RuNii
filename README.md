# RuNii

A fast, lightweight, standalone **NIfTI-1 (`.nii` / `.nii.gz`)** medical image viewer written in Rust, inspired by [MRIcroGL](https://github.com/rordenlab/MRIcroGL).

![RuNii Screenshot](docs/screenshot.png)

---

## Features

- **Orthogonal & Single-Plane Viewing**
  - Simultaneous **Coronal**, **Sagittal**, and **Axial** orthogonal slices, or single-plane full view.
  - Automatic anatomical **RAS+** orientation derived from the NIfTI 4×4 `sform`/`qform` affine (correctly handles RAS, LPS, PSL, PIR, and other acquisition orientations) with accurate `L/R`, `A/P`, `S/I` labels and physical aspect-ratio scaling (`pixdim`).
  - Synchronized crosshairs, click-and-drag cursor navigation, and mouse-wheel slice scrolling.
- **Multi-Layer Overlays**
  - Load one or more overlay volumes on top of the base image.
  - Per-overlay **opacity slider** (directly in the Layers list and Display Settings), visibility toggle, zero-transparency, and min-value thresholding.
  - Automatic world-space (mm) nearest-neighbor resampling when overlays have different dimensions or affines.
- **Colormaps & Value Range (Windowing)**
  - 12 built-in colormaps (**Jet** default, Grayscale, Hot, Cool, Blue-White-Red, Viridis, Plasma, Inferno, Turbo, Red, Green, Blue) with invert toggle and live colorbar.
  - Manual **Min / Max** controls plus **Auto (2–98%)**, **Full**, and **Symmetric** (`-max..+max`, ideal for B0 fieldmaps) presets.
- **4D Volume Support & Evolution Curve**
  - Supports 4D NIfTI datasets with time slider, step buttons, and Play/Pause at adjustable FPS.
  - Displays an interactive **4D voxel evolution curve** in the bottom-right quadrant at the current crosshair position (click or drag on the curve to scrub time points). For 3D volumes, the bottom-right quadrant stays clean and empty.
- **File-Change Detection & One-Click Reload**
  - Automatically monitors loaded base and overlay files on disk without locking them.
  - Highlights a prominent **File Changed — Reload** button when an external tool overwrites a file, reloading in place while preserving your view settings.
- **Cross-Instance Yoke**
  - Toggle **Yoke** in multiple running instances of `RuNii` to synchronize their crosshairs in world (mm) coordinates and 4D time index in real time.
- **NIfTI Header Inspector**
  - Dedicated **Show Header** window displaying all NIfTI-1 header fields, data range, and the effective 4×4 voxel-to-world affine for the base image and every overlay.
- **Live Window Title**
  - Displays the filename, voxel index `[x, y, z]`, world position `(mm)`, base voxel value, 4D time index, and active overlay values directly in the window title bar.

---

## Building from Source

### Prerequisites
- [Rust toolchain](https://rustup.rs/) (Edition 2021, tested with `rustc` stable on Windows MSVC)

### Build & Run
```powershell
git clone <your-repo-url>
cd RuNii

# Run tests
cargo test

# Build optimized release binary
cargo build --release
```

The standalone executable is generated at:
```
target\release\RuNii.exe
```

---

## Usage

### Launch GUI
```powershell
.\target\release\RuNii.exe
```

### Open files from the command line
Pass a base NIfTI file and optionally one or more overlay files:
```powershell
.\target\release\RuNii.exe path\to\base.nii
.\target\release\RuNii.exe path\to\base.nii.gz path\to\overlay1.nii path\to\overlay2.nii
```

### Check version
```powershell
.\target\release\RuNii.exe --version
```

### Controls
| Action | Control |
|---|---|
| Move crosshair | Click or drag on any slice |
| Step slices | Mouse wheel over a slice (or use left-panel sliders) |
| Scrub 4D time point | Click or drag on the 4D curve (or use 4D controls) |
| Open file | **Open Base**, **Add Overlay**, or drag & drop `.nii`/`.nii.gz` onto the window |
| Sync multiple windows | Enable **Yoke** in two or more running instances |

---

## Project Structure

```
RuNii/
├── Cargo.toml                  # Crate metadata, version, and dependencies
├── build.rs                    # Embeds Windows icon and version metadata into the .exe
├── docs/
│   └── screenshot.png          # Application screenshot
├── src/
│   ├── main.rs                 # Entry point, CLI args, window & icon setup
│   ├── app.rs                  # egui/eframe UI, orthogonal renderer, 4D curve, header view
│   ├── nifti_io.rs             # NIfTI-1 (.nii / .nii.gz) reader, affines, RAS+ orientation
│   ├── colormaps.rs            # Colormap definitions and LUT sampling
│   ├── watcher.rs              # Non-locking file modification detection
│   ├── yoke.rs                 # Cross-instance world-coordinate synchronization
│   └── nifti_viewer_icon.ico   # Application icon
└── README.md
```

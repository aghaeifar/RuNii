# RuNii

A lightweight, standalone **NIfTI**  viewer written in Rust, inspired by [MRIcroGL](https://github.com/rordenlab/MRIcroGL).

![RuNii Screenshot](docs/screenshot.png)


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

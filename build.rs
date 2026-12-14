fn main() {
    println!("cargo:rerun-if-changed=src/nifti_viewer_icon.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("src/nifti_viewer_icon.ico");
        res.set("ProductName", "RuNii");
        res.set(
            "FileDescription",
            "Lightweight Rust NIfTI-1 viewer inspired by MRIcroGL",
        );
        res.compile().expect("Failed to compile Windows icon resource");
    }
}

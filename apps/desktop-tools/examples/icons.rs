//! Rasterize the built-in artwork for packaging, without linking an SVG engine into i2app.
use resvg::{tiny_skia, usvg};
use std::{fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = Path::new("target/desktop-icons");
    fs::create_dir_all(output)?;
    for (id, source) in [
        ("notes", "examples/notes/icon.svg"),
        ("settings", "apps/system-settings/icon.svg"),
        ("app-manager", "apps/desktop-tools/app-manager.svg"),
        ("task-manager", "apps/desktop-tools/task-manager.svg"),
        ("files", "apps/desktop-tools/files.svg"),
    ] {
        let tree = usvg::Tree::from_data(
            &fs::read(source)?,
            &usvg::Options::default(),
            &usvg::Resolvers::default(),
        )?;
        let size = tree.size().to_int_size();
        let mut icon = tiny_skia::Pixmap::new(size.width(), size.height()).ok_or(source)?;
        resvg::render(&tree, tiny_skia::Transform::identity(), &mut icon.as_mut());
        icon.save_png(output.join(format!("{id}.png")))?;
    }
    Ok(())
}

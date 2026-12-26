# Why this copy exists

This is svgr 0.46.1 from crates.io (MPL-2.0, see `LICENSE.txt`), the library fframes
1.4.0 draws with. One thing differs: `draw_raster` in `src/image.rs` uses bilinear
filtering for images drawn at or below their own size and keeps bicubic for enlarged
ones. svgr has no setting for it, and bicubic took about 80% of the drawing time in
screenshot reels. The examples, benches and their dev-dependencies are left out.

To go back to the published crate, delete this folder and the `[patch.crates-io]`
entry in the root `Cargo.toml`. Reels look the same and screenshot reels render slower.

//! Native OS drag-out — what lets a track be dragged straight onto
//! Premiere Pro's timeline (or into Explorer, a DAW, ...). Windows takes
//! over the mouse until the drop, so this call blocks until it's done.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Returns whether the files were dropped somewhere outside Disc.
pub fn start_file_drag(frame: &eframe::Frame, paths: Vec<PathBuf>) -> Result<bool, String> {
    let icon = drag::Image::Raw(include_bytes!("../assets/drag-icon.png").to_vec());
    let end = Arc::new(Mutex::new(None));
    let end_cb = end.clone();
    drag::start_drag(
        frame,
        drag::DragItem::Files(paths),
        icon,
        move |result, cursor| {
            if matches!(result, drag::DragResult::Dropped) {
                *end_cb.lock().unwrap() = Some((cursor.x, cursor.y));
            }
        },
        drag::Options::default(),
    )
    .map_err(|e| e.to_string())?;
    let dropped_at = end.lock().unwrap().take();
    Ok(dropped_at.is_some_and(|(x, y)| !crate::window::is_ours_at(frame, x, y)))
}

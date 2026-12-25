//! The free part of a bar has the colour of a card, so only its outline shows where the bar ends.

use iced::widget::container;
use iced::{Padding, Rectangle, Size, window};

use super::focus::{budgets, entry_form};
use super::not_loaded::{self, opened};
use super::projects::{budget, projects_page};
use crate::app::drawn::{Drawn, draw};
use crate::app::harvest_stub::entry;
use crate::app::{EasyHarvest, Page};

/// How much brighter than the free part the outline is, of 255.
const VISIBLE: u32 = 20;

/// The page `down` pixels lower than it is.
async fn moved(app: &EasyHarvest, down: f32) -> Drawn {
    let page = container(app.view(window::Id::unique())).padding(Padding::ZERO.top(down));
    draw(page.into(), Size::new(520.0, 2000.0)).await
}

/// The bars of `height` on the page; the filled parts of those tested here are short.
fn bars(drawn: &Drawn, height: f32) -> Vec<Rectangle> {
    let is_bar = |at: &&Rectangle| (at.height - height).abs() < 0.1 && at.width > 200.0;
    drawn.boxes().iter().filter(is_bar).copied().collect()
}

/// The pixel `at` lies in.
fn pixel(at: f32) -> usize {
    let at = Rectangle::with_size(Size::new(at.floor(), 1.0));
    usize::try_from(at.snap().unwrap().width).unwrap()
}

/// Whether the upper edge of `bar` is seen near its right end. Where it lies between two rows of
/// pixels it is in both.
fn has_outline(drawn: &Drawn, bar: Rectangle) -> bool {
    let x = pixel(bar.x + bar.width - 8.0);
    let row = |at| u32::from(drawn.picture[pixel(at)][x][0]);
    let free = row(bar.center_y());
    let edge = [bar.y, bar.y + 1.0].map(|at| row(at).saturating_sub(free));
    edge.iter().sum::<u32>() >= VISIBLE
}

#[tokio::test]
async fn the_free_part_of_every_bar_has_a_visible_outline() {
    let dirs: [_; 3] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let mut billable = opened(dirs[0].path(), &Page::Billable);
    let entries = vec![entry(1, "2025-01-15", 1.5, 1, false)];
    let answer = not_loaded::billable(&billable, Ok(entries));
    drop(billable.update(answer));
    let managed = vec![budget(10, 0.0, false), budget(11, 8.0, false)];
    let projects = projects_page(dirs[1].path(), managed);
    let mut day = entry_form(dirs[2].path(), true);
    budgets(&mut day, true);

    let mut faint = Vec::new();
    // On Projects the gaps between the cards are boxes of 4 px.
    for (name, app, heights) in [
        ("billable", billable, &[6.0, 4.0][..]),
        ("projects", projects, &[6.0]),
        ("day", day, &[6.0, 4.0]),
    ] {
        // Wherever the bar lies among the pixels.
        for down in [0.0, 0.25, 0.5, 0.75] {
            let drawn = moved(&app, down).await;
            for height in heights {
                let bars = bars(&drawn, *height);
                assert!(!bars.is_empty(), "{name}: {height}");
                if !bars.iter().all(|bar| has_outline(&drawn, *bar)) {
                    faint.push((name, height, down));
                }
            }
        }
    }
    assert!(faint.is_empty(), "{faint:#?}");
}

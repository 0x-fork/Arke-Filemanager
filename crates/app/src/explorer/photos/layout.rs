//! The photo wall's masonry (#289), without GPUI: where each picture goes, which are on screen,
//! which the marquee reaches and where the arrow keys go. Plain `f32` logical pixels, so it can be
//! tested without a window.
//!
//! Each picture goes into the column that is shortest so far, as wide as the column and as tall as
//! its own shape asks (masonic's rule, as Afilmory uses it): nothing is cropped, and since every
//! height comes from the shape alone, laying out never waits for a picture. The columns fill the
//! width exactly (their count from the size asked for). Picture `n` always lands near the pictures
//! before it, so the list's order reads top to bottom, left to right, roughly.

/// Shapes past these are drawn letterboxed in a tile of this shape, so a panorama doesn't become a
/// sliver and a tall strip doesn't fill the screen.
pub(crate) const MIN_ASPECT: f32 = 1. / 3.;
pub(crate) const MAX_ASPECT: f32 = 3.;

/// A picture's place, in the wall's own coordinates (the top of the list is 0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Cell {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl Cell {
    pub(crate) fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub(crate) fn right(&self) -> f32 {
        self.x + self.w
    }

    fn center_x(&self) -> f32 {
        self.x + self.w / 2.
    }

    fn center_y(&self) -> f32 {
        self.y + self.h / 2.
    }
}

/// What the wall is laid out in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    /// The list's width.
    pub(crate) width: f32,
    /// The column width asked for; the columns come out this wide or a little wider.
    pub(crate) column: f32,
    /// Space between pictures, across and down.
    pub(crate) gap: f32,
    /// Space before the first picture at the top, and after the last at the bottom.
    pub(crate) top: f32,
    pub(crate) bottom: f32,
    /// Space at the left and right ends.
    pub(crate) side: f32,
}

/// The wall as laid out: each item's cell, in list order, and each column's items top down.
#[derive(Debug, Default)]
pub(crate) struct Wall {
    pub(crate) col_w: f32,
    pub(crate) cells: Vec<Cell>,
    columns: Vec<Vec<u32>>,
    /// Which column each item is in.
    column_of: Vec<u32>,
    /// From the top of the list to below the last picture, the bottom space included.
    pub(crate) height: f32,
}

/// Up or down the wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Vertical {
    Up,
    Down,
}

/// The shape a picture is drawn in: its own (width over height), kept between [`MIN_ASPECT`] and
/// [`MAX_ASPECT`]; `fallback` when it isn't known (yet).
pub(crate) fn tile_aspect(aspect: Option<f32>, fallback: f32) -> f32 {
    let aspect = aspect
        .filter(|a| a.is_finite() && *a > 0.)
        .unwrap_or(fallback);
    aspect.clamp(MIN_ASPECT, MAX_ASPECT)
}

/// Lays out items of these shapes (width over height, each already a [`tile_aspect`]).
pub(crate) fn masonry(aspects: &[f32], frame: &Frame) -> Wall {
    let usable = (frame.width - 2. * frame.side).max(1.);
    let column = frame.column.max(1.);
    // As many columns as fit at the width asked for; they then share what is left.
    let cols = (((usable + frame.gap) / (column + frame.gap)).floor() as usize).max(1);
    let col_w = ((usable - frame.gap * (cols - 1) as f32) / cols as f32).max(1.);
    let mut heights = vec![frame.top; cols];
    let mut cells = Vec::with_capacity(aspects.len());
    let mut columns = vec![Vec::new(); cols];
    let mut column_of = Vec::with_capacity(aspects.len());
    for (ix, &aspect) in aspects.iter().enumerate() {
        // The shortest column; the leftmost of equal ones.
        let c = heights
            .iter()
            .enumerate()
            .fold(0, |best, (c, h)| if *h < heights[best] { c } else { best });
        let h = (col_w / aspect.max(MIN_ASPECT)).max(1.);
        cells.push(Cell {
            x: frame.side + c as f32 * (col_w + frame.gap),
            y: heights[c],
            w: col_w,
            h,
        });
        columns[c].push(ix as u32);
        column_of.push(c as u32);
        heights[c] += h + frame.gap;
    }
    let tallest = heights.iter().copied().fold(frame.top, f32::max);
    let height = if aspects.is_empty() {
        frame.top + frame.bottom
    } else {
        tallest - frame.gap + frame.bottom
    };
    Wall {
        col_w,
        cells,
        columns,
        column_of,
        height,
    }
}

impl Wall {
    #[cfg(test)]
    pub(crate) fn cols(&self) -> usize {
        self.columns.len()
    }

    pub(crate) fn len(&self) -> usize {
        self.cells.len()
    }

    /// The items with any part between `top` and `bottom`, in list order.
    pub(crate) fn visible(&self, top: f32, bottom: f32) -> Vec<usize> {
        let mut out = Vec::new();
        for column in &self.columns {
            let start = column.partition_point(|&i| self.cells[i as usize].bottom() < top);
            out.extend(
                column[start..]
                    .iter()
                    .map(|&i| i as usize)
                    .take_while(|&i| self.cells[i].y <= bottom),
            );
        }
        out.sort_unstable();
        out
    }

    /// The items a marquee from `(x0, y0)` to `(x1, y1)` reaches into, in list order.
    pub(crate) fn in_box(&self, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) -> Vec<usize> {
        let (left, right) = (x0.min(x1), x0.max(x1));
        let mut hits = self.visible(y0.min(y1), y0.max(y1));
        hits.retain(|&i| {
            let cell = self.cells[i];
            cell.x <= right && cell.right() >= left
        });
        hits
    }

    /// The first item (in list order) of those crossing the line `y`, or the first below it: what
    /// the top of the screen shows.
    pub(crate) fn first_at(&self, y: f32) -> Option<usize> {
        self.columns
            .iter()
            .filter_map(|column| {
                let at = column.partition_point(|&i| self.cells[i as usize].bottom() < y);
                column.get(at).map(|&i| i as usize)
            })
            .min()
    }

    /// Up or Down from `from`: the next picture in its column, or where its column has none, the
    /// nearest one that way, by distance with the sideways part counted double (so a picture
    /// straight under wins over one diagonally closer). `None` at the top or the bottom.
    pub(crate) fn step(&self, from: usize, way: Vertical) -> Option<usize> {
        let here = *self.cells.get(from)?;
        let column = &self.columns[*self.column_of.get(from)? as usize];
        let at = column.iter().position(|&i| i as usize == from)?;
        let next = match way {
            Vertical::Up => at.checked_sub(1).and_then(|a| column.get(a)),
            Vertical::Down => column.get(at + 1),
        };
        if let Some(&next) = next {
            return Some(next as usize);
        }
        let slack = 0.5;
        self.cells
            .iter()
            .enumerate()
            .filter(|&(i, cell)| {
                i != from
                    && match way {
                        Vertical::Up => cell.bottom() <= here.y + slack,
                        Vertical::Down => cell.y >= here.bottom() - slack,
                    }
            })
            .map(|(i, cell)| {
                let dy = match way {
                    Vertical::Up => here.y - cell.bottom(),
                    Vertical::Down => cell.y - here.bottom(),
                };
                let dx = (cell.center_x() - here.center_x()).abs();
                (dy.max(0.) + 2. * dx, i)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, i)| i)
    }

    /// Page Up or Down from `from`, `by` down (negative: up): the picture in the same column at
    /// that height, or the column's last or first one past its end.
    pub(crate) fn page(&self, from: usize, by: f32) -> usize {
        let (Some(here), Some(&c)) = (self.cells.get(from), self.column_of.get(from)) else {
            return from;
        };
        let column = &self.columns[c as usize];
        let target = here.center_y() + by;
        let at = column.partition_point(|&i| self.cells[i as usize].bottom() < target);
        column
            .get(at.min(column.len().saturating_sub(1)))
            .map_or(from, |&i| i as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: f32, column: f32) -> Frame {
        Frame {
            width,
            column,
            gap: 4.,
            top: 0.,
            bottom: 0.,
            side: 0.,
        }
    }

    /// Each picture goes into the shortest column, keeps its shape, and the columns fill the
    /// width: 4 columns of 100 at 412 wide with 4 px gaps.
    #[test]
    fn pictures_go_into_the_shortest_column_at_their_own_shape() {
        // Portrait, landscape, square, landscape, then one more.
        let wall = masonry(&[0.5, 2., 1., 2., 1.], &frame(412., 100.));
        assert_eq!(wall.cols(), 4);
        assert!((wall.col_w - 100.).abs() < 0.01);
        let at = |i: usize| (wall.cells[i].x, wall.cells[i].y, wall.cells[i].h);
        assert_eq!(at(0), (0., 0., 200.));
        assert_eq!(at(1), (104., 0., 50.));
        assert_eq!(at(2), (208., 0., 100.));
        assert_eq!(at(3), (312., 0., 50.));
        // Columns 1 and 3 end at 54; the leftmost of them takes the next one.
        assert_eq!(at(4), (104., 54., 100.));
        assert_eq!(wall.height, 200.);
    }

    /// A narrow list still gets one column, as wide as it is; columns get wider rather than leave
    /// a gap at the end.
    #[test]
    fn the_columns_fill_the_width() {
        let one = masonry(&[1.], &frame(80., 200.));
        assert_eq!((one.cols(), one.col_w), (1, 80.));
        let wide = masonry(&[1.; 3], &frame(500., 160.));
        assert_eq!(wide.cols(), 3);
        let used = wide.col_w * 3. + 4. * 2.;
        assert!((used - 500.).abs() < 0.01);
        assert!(wide.col_w >= 160.);
        let empty = masonry(&[], &frame(500., 160.));
        assert_eq!((empty.len(), empty.height), (0, 0.));
    }

    #[test]
    fn shapes_are_kept_within_bounds() {
        assert_eq!(tile_aspect(Some(10.), 1.), MAX_ASPECT);
        assert_eq!(tile_aspect(Some(0.01), 1.), MIN_ASPECT);
        assert_eq!(tile_aspect(None, 4. / 3.), 4. / 3.);
        assert_eq!(tile_aspect(Some(f32::NAN), 1.5), 1.5);
        assert_eq!(tile_aspect(Some(1.5), 1.), 1.5);
    }

    /// Only the pictures crossing the band are drawn; the marquee takes those it reaches.
    #[test]
    fn visible_pictures_and_the_marquee() {
        let wall = masonry(&[1.; 12], &frame(308., 100.));
        // 3 columns of 100 at 0, 104 and 208; 4 rows of 100 with 4 px gaps: at 0, 104, 208, 312.
        assert_eq!(wall.visible(110., 200.), vec![3, 4, 5]);
        assert_eq!(wall.visible(0., 1000.).len(), 12);
        assert_eq!(wall.visible(500., 600.), Vec::<usize>::new());
        // A box from the middle of the first picture to the gap after the second row's second.
        assert_eq!(wall.in_box((50., 50.), (205., 150.)), vec![0, 1, 3, 4]);
        assert_eq!(wall.first_at(150.), Some(3));
        assert_eq!(wall.first_at(102.), Some(3), "in the gap: the row below");
    }

    /// Up and Down stay in the column; past its end they go to the nearest picture that way.
    #[test]
    fn up_and_down_go_to_the_nearest_picture_that_way() {
        // Column 0: a tall one (0); column 1: two short ones (1, 2) stacked.
        let wall = masonry(&[0.5, 2., 2.], &frame(204., 100.));
        assert_eq!(wall.cols(), 2);
        assert_eq!(wall.step(1, Vertical::Down), Some(2));
        assert_eq!(wall.step(2, Vertical::Up), Some(1));
        assert_eq!(wall.step(1, Vertical::Up), None, "the top");
        // Below the short ones' column end there's nothing; from the tall one neither.
        assert_eq!(wall.step(0, Vertical::Down), None);
        // 0 in column 0 (100 tall); 1 in column 1 (a third of that), 2 under it in column 1
        // (which ends at 141 then); 3 under 0 in column 0, at 104.
        let wall = masonry(&[1., 3., 1., 1.], &frame(204., 100.));
        assert_eq!((wall.cells[3].x, wall.cells[3].y), (0., 104.));
        assert_eq!(wall.step(0, Vertical::Down), Some(3));
        assert_eq!(wall.step(3, Vertical::Up), Some(0));
        // Down from 2 (column 1's last): nothing lies wholly below it.
        assert_eq!(wall.step(2, Vertical::Down), None);
        // Page Down moves a screen within the column.
        let tall = masonry(&[1.; 30], &frame(308., 100.));
        assert_eq!(tall.page(0, 312.), 9, "three rows down, same column");
        assert_eq!(tall.page(9, -1000.), 0, "past the top: the column's first");
        assert_eq!(tall.page(27, 1000.), 27, "past the end: the column's last");
    }
}

use thiserror::Error;

#[derive(Debug, Error)]
pub enum GridError {
    #[error("grid rect exceeds grid bounds: {0}")]
    OutOfBounds(GridRect),
    #[error("grid rect has zero size: {0}")]
    ZeroSize(GridRect),
}

/// Pixel-space rectangle representing a display region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The usable area of a display (excluding menu bar, dock, etc).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A rectangle in grid coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GridRect {
    pub col: u8,
    pub row: u8,
    pub width: u8,
    pub height: u8,
}

impl std::fmt::Display for GridRect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "col={} row={} {}x{}",
            self.col, self.row, self.width, self.height
        )
    }
}

impl GridRect {
    pub const fn new(col: u8, row: u8, width: u8, height: u8) -> Self {
        Self {
            col,
            row,
            width,
            height,
        }
    }
}

/// A fixed grid that maps grid coordinates to screen pixels.
#[derive(Debug, Clone)]
pub struct Grid {
    pub cols: u8,
    pub rows: u8,
}

impl Default for Grid {
    fn default() -> Self {
        Self { cols: 12, rows: 12 }
    }
}

impl Grid {
    pub const fn new(cols: u8, rows: u8) -> Self {
        Self { cols, rows }
    }

    /// Validate that a `GridRect` fits within this grid and has non-zero size.
    pub fn validate(&self, rect: GridRect) -> Result<(), GridError> {
        if rect.width == 0 || rect.height == 0 {
            return Err(GridError::ZeroSize(rect));
        }
        if rect.col + rect.width > self.cols || rect.row + rect.height > self.rows {
            return Err(GridError::OutOfBounds(rect));
        }
        Ok(())
    }

    /// Convert a grid rectangle to a pixel-space screen rectangle.
    pub fn to_screen_rect(
        &self,
        rect: GridRect,
        bounds: DisplayBounds,
    ) -> Result<ScreenRect, GridError> {
        self.validate(rect)?;

        let cell_w = bounds.width / f64::from(self.cols);
        let cell_h = bounds.height / f64::from(self.rows);

        Ok(ScreenRect {
            x: bounds.x + f64::from(rect.col) * cell_w,
            y: bounds.y + f64::from(rect.row) * cell_h,
            width: f64::from(rect.width) * cell_w,
            height: f64::from(rect.height) * cell_h,
        })
    }
}

/// Compute a tiled layout for `n` windows on a grid of `cols` × `rows`.
///
/// Returns grid rects in assignment order: primary (largest) slot first, then
/// secondary slots left-to-right, top-to-bottom. Uses a master-stack layout:
///
/// - 1 window  → full screen
/// - 2 windows → left / right halves
/// - 3 windows → left half, top-right quarter, bottom-right quarter
/// - 4 windows → four equal quadrants
/// - n > 4     → left half (master) + right column split evenly among the rest
///
/// Returns an empty vec when `n == 0`.
pub fn tile_layout(n: usize, cols: u8, rows: u8) -> Vec<GridRect> {
    if n == 0 || cols == 0 || rows == 0 {
        return vec![];
    }

    let half_cols = cols / 2;
    let right_cols = cols - half_cols;
    let half_rows = rows / 2;
    let bot_rows = rows - half_rows;

    match n {
        1 => vec![GridRect::new(0, 0, cols, rows)],
        2 => vec![
            GridRect::new(0, 0, half_cols, rows),
            GridRect::new(half_cols, 0, right_cols, rows),
        ],
        3 => vec![
            GridRect::new(0, 0, half_cols, rows),
            GridRect::new(half_cols, 0, right_cols, half_rows),
            GridRect::new(half_cols, half_rows, right_cols, bot_rows),
        ],
        4 => vec![
            GridRect::new(0, 0, half_cols, half_rows),
            GridRect::new(half_cols, 0, right_cols, half_rows),
            GridRect::new(0, half_rows, half_cols, bot_rows),
            GridRect::new(half_cols, half_rows, right_cols, bot_rows),
        ],
        n => {
            // Master-stack: primary window on left, remaining stack on right.
            let stack = n - 1;
            let mut rects = Vec::with_capacity(n);
            rects.push(GridRect::new(0, 0, half_cols, rows));
            let base_h = (rows / stack as u8).max(1);
            for i in 0..stack {
                let row = (i as u8).saturating_mul(base_h);
                let height = if i == stack - 1 {
                    rows.saturating_sub(row).max(1)
                } else {
                    base_h
                };
                rects.push(GridRect::new(half_cols, row, right_cols, height));
            }
            rects
        }
    }
}

/// Named preset positions on a 12-column grid.
pub mod presets {
    use super::GridRect;

    pub const FULL: GridRect = GridRect::new(0, 0, 12, 12);
    pub const LEFT_HALF: GridRect = GridRect::new(0, 0, 6, 12);
    pub const RIGHT_HALF: GridRect = GridRect::new(6, 0, 6, 12);
    pub const LEFT_THIRD: GridRect = GridRect::new(0, 0, 4, 12);
    pub const CENTER_THIRD: GridRect = GridRect::new(4, 0, 4, 12);
    pub const RIGHT_THIRD: GridRect = GridRect::new(8, 0, 4, 12);
    pub const LEFT_TWO_THIRDS: GridRect = GridRect::new(0, 0, 8, 12);
    pub const RIGHT_TWO_THIRDS: GridRect = GridRect::new(4, 0, 8, 12);

    /// Look up a preset by name.
    pub fn by_name(name: &str) -> Option<GridRect> {
        match name {
            "full" => Some(FULL),
            "left-half" => Some(LEFT_HALF),
            "right-half" => Some(RIGHT_HALF),
            "left-third" => Some(LEFT_THIRD),
            "center-third" => Some(CENTER_THIRD),
            "right-third" => Some(RIGHT_THIRD),
            "left-two-thirds" => Some(LEFT_TWO_THIRDS),
            "right-two-thirds" => Some(RIGHT_TWO_THIRDS),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: DisplayBounds = DisplayBounds {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };

    #[test]
    fn full_grid_covers_display() {
        let grid = Grid::default();
        let rect = grid.to_screen_rect(presets::FULL, DISPLAY).expect("valid");
        assert_eq!(rect.x, 0.0);
        assert_eq!(rect.y, 0.0);
        assert_eq!(rect.width, 1920.0);
        assert_eq!(rect.height, 1080.0);
    }

    #[test]
    fn left_half() {
        let grid = Grid::default();
        let rect = grid
            .to_screen_rect(presets::LEFT_HALF, DISPLAY)
            .expect("valid");
        assert_eq!(rect.x, 0.0);
        assert_eq!(rect.width, 960.0);
        assert_eq!(rect.height, 1080.0);
    }

    #[test]
    fn right_half() {
        let grid = Grid::default();
        let rect = grid
            .to_screen_rect(presets::RIGHT_HALF, DISPLAY)
            .expect("valid");
        assert_eq!(rect.x, 960.0);
        assert_eq!(rect.width, 960.0);
    }

    #[test]
    fn thirds() {
        let grid = Grid::default();
        let cell_w = 1920.0 / 12.0;

        let left = grid
            .to_screen_rect(presets::LEFT_THIRD, DISPLAY)
            .expect("valid");
        assert_eq!(left.x, 0.0);
        assert_eq!(left.width, cell_w * 4.0);

        let center = grid
            .to_screen_rect(presets::CENTER_THIRD, DISPLAY)
            .expect("valid");
        assert_eq!(center.x, cell_w * 4.0);

        let right = grid
            .to_screen_rect(presets::RIGHT_THIRD, DISPLAY)
            .expect("valid");
        assert_eq!(right.x, cell_w * 8.0);
    }

    #[test]
    fn display_with_offset() {
        let bounds = DisplayBounds {
            x: 100.0,
            y: 25.0,
            width: 1920.0,
            height: 1055.0,
        };
        let grid = Grid::default();
        let rect = grid
            .to_screen_rect(GridRect::new(0, 0, 6, 12), bounds)
            .expect("valid");
        assert_eq!(rect.x, 100.0);
        assert_eq!(rect.y, 25.0);
        assert_eq!(rect.width, 960.0);
        assert_eq!(rect.height, 1055.0);
    }

    #[test]
    fn out_of_bounds() {
        let grid = Grid::default();
        let result = grid.to_screen_rect(GridRect::new(10, 0, 6, 12), DISPLAY);
        assert!(result.is_err());
    }

    #[test]
    fn zero_width() {
        let grid = Grid::default();
        let result = grid.to_screen_rect(GridRect::new(0, 0, 0, 12), DISPLAY);
        assert!(matches!(result, Err(GridError::ZeroSize(_))));
    }

    #[test]
    fn zero_height() {
        let grid = Grid::default();
        let result = grid.to_screen_rect(GridRect::new(0, 0, 6, 0), DISPLAY);
        assert!(matches!(result, Err(GridError::ZeroSize(_))));
    }

    #[test]
    fn custom_grid_size() {
        let grid = Grid::new(6, 6);
        let rect = grid
            .to_screen_rect(GridRect::new(0, 0, 3, 6), DISPLAY)
            .expect("valid");
        assert_eq!(rect.width, 960.0);
        assert_eq!(rect.height, 1080.0);
    }

    #[test]
    fn preset_lookup() {
        assert_eq!(presets::by_name("left-half"), Some(presets::LEFT_HALF));
        assert_eq!(presets::by_name("full"), Some(presets::FULL));
        assert_eq!(presets::by_name("nonexistent"), None);
    }
}

use cairo::Rectangle;
use config::def::widgets::app_menu::{AppMenuConfig, SearchPosition};

#[derive(Debug, Clone)]
pub struct AppMenuLayout {
    pub total_width: f64,
    pub total_height: f64,
    pub search_rect: Rectangle,
    pub grid_viewport: Rectangle,
    pub scrollbar_track: Option<Rectangle>,
    pub columns: usize,
    pub cell_width: f64,
    pub cell_height: f64,
    pub item_gap: f64,
}

impl AppMenuLayout {
    pub fn compute(config: &AppMenuConfig) -> Self {
        let columns = config.columns.max(1);
        let visible_rows = config.visible_rows.max(1);
        let cell_width = config.cell_width.max(24.0);
        let cell_height = config.cell_height.max(24.0);
        let item_gap = config.item_gap.max(0.0);

        let grid_w = (columns as f64) * cell_width + ((columns - 1) as f64) * item_gap;
        let grid_h = (visible_rows as f64) * cell_height + ((visible_rows - 1) as f64) * item_gap;

        let sb_reserve = if config.scrollbar_width > 0.0 {
            config.scrollbar_width + 6.0
        } else {
            0.0
        };
        let inner_w = grid_w + sb_reserve;
        let search_h = config.search.height.max(24.0);
        let gap = config.gap.max(0.0);

        let left = config.margins.left.max(0) as f64;
        let right = config.margins.right.max(0) as f64;
        let top = config.margins.top.max(0) as f64;
        let bottom = config.margins.bottom.max(0) as f64;

        let total_width = left + inner_w + right;
        let total_height = top + search_h + gap + grid_h + bottom;

        let (search_y, grid_y) = match config.search.position {
            SearchPosition::Top => (top, top + search_h + gap),
            SearchPosition::Bottom => (top + grid_h + gap, top),
        };

        let search_rect = Rectangle::new(left, search_y, inner_w, search_h);
        let grid_viewport = Rectangle::new(left, grid_y, grid_w, grid_h);
        let scrollbar_track = (config.scrollbar_width > 0.0)
            .then(|| Rectangle::new(left + grid_w + 6.0, grid_y, config.scrollbar_width, grid_h));

        Self {
            total_width,
            total_height,
            search_rect,
            grid_viewport,
            scrollbar_track,
            columns,
            cell_width,
            cell_height,
            item_gap,
        }
    }

    pub fn row_stride(&self) -> f64 {
        self.cell_height + self.item_gap
    }

    pub fn total_rows(&self, item_count: usize) -> usize {
        if item_count == 0 {
            0
        } else {
            item_count.div_ceil(self.columns)
        }
    }

    pub fn content_height(&self, item_count: usize) -> f64 {
        let rows = self.total_rows(item_count);
        if rows == 0 {
            0.0
        } else {
            (rows as f64) * self.cell_height + ((rows - 1) as f64) * self.item_gap
        }
    }

    pub fn max_scroll(&self, item_count: usize) -> f64 {
        (self.content_height(item_count) - self.grid_viewport.height()).max(0.0)
    }

    pub fn visible_row_range(&self, item_count: usize, scroll_offset: f64) -> (usize, usize) {
        let total_rows = self.total_rows(item_count);
        if total_rows == 0 {
            return (0, 0);
        }
        let stride = self.row_stride().max(1.0);
        let first = (scroll_offset.max(0.0) / stride).floor() as usize;
        let last_exclusive =
            ((scroll_offset.max(0.0) + self.grid_viewport.height()) / stride).ceil() as usize;
        (first.min(total_rows), last_exclusive.min(total_rows))
    }

    pub fn cell_rect(&self, index: usize, scroll_offset: f64) -> Rectangle {
        let row = index / self.columns;
        let col = index % self.columns;
        let x = self.grid_viewport.x() + (col as f64) * (self.cell_width + self.item_gap);
        let y = self.grid_viewport.y() + (row as f64) * self.row_stride() - scroll_offset;
        Rectangle::new(x, y, self.cell_width, self.cell_height)
    }

    pub fn hit_test_item(
        &self,
        x: f64,
        y: f64,
        item_count: usize,
        scroll_offset: f64,
    ) -> Option<usize> {
        if item_count == 0
            || x < self.grid_viewport.x()
            || x >= self.grid_viewport.x() + self.grid_viewport.width()
            || y < self.grid_viewport.y()
            || y >= self.grid_viewport.y() + self.grid_viewport.height()
        {
            return None;
        }
        let local_x = x - self.grid_viewport.x();
        let local_y = y - self.grid_viewport.y() + scroll_offset;
        let col_stride = self.cell_width + self.item_gap;
        let row_stride = self.row_stride();
        let col = (local_x / col_stride).floor() as usize;
        let row = (local_y / row_stride).floor() as usize;
        if col >= self.columns {
            return None;
        }
        let in_cell_x = local_x - (col as f64) * col_stride;
        let in_cell_y = local_y - (row as f64) * row_stride;
        if in_cell_x > self.cell_width || in_cell_y > self.cell_height {
            return None;
        }
        let idx = row * self.columns + col;
        (idx < item_count).then_some(idx)
    }

    pub fn ensure_visible(&self, index: usize, item_count: usize, scroll_offset: f64) -> f64 {
        if item_count == 0 {
            return 0.0;
        }
        let row = index / self.columns;
        let top = (row as f64) * self.row_stride();
        let bottom = top + self.cell_height;
        let max_scroll = self.max_scroll(item_count);
        let mut next = scroll_offset.clamp(0.0, max_scroll);
        if top < next {
            next = top;
        } else if bottom > next + self.grid_viewport.height() {
            next = bottom - self.grid_viewport.height();
        }
        next.clamp(0.0, max_scroll)
    }

    pub fn navigate(&self, current: usize, item_count: usize, dx: isize, dy: isize) -> usize {
        if item_count == 0 {
            return 0;
        }
        let current = current.min(item_count - 1);
        let mut next = current as isize;
        if dx != 0 {
            next = (next + dx).clamp(0, (item_count - 1) as isize);
        }
        if dy != 0 {
            let delta = dy * (self.columns as isize);
            let candidate = next + delta;
            if candidate >= 0 && candidate < item_count as isize {
                next = candidate;
            } else if dy > 0 {
                next = (item_count - 1) as isize;
            }
        }
        next as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_scroll_and_2d_navigation_handle_partial_rows_and_empty_lists() {
        let cfg = AppMenuConfig {
            columns: 4,
            visible_rows: 2,
            ..Default::default()
        };
        let layout = AppMenuLayout::compute(&cfg);

        assert_eq!(layout.max_scroll(0), 0.0);
        assert_eq!(layout.hit_test_item(20.0, 20.0, 0, 0.0), None);
        assert_eq!(layout.navigate(0, 0, 1, 0), 0);

        // 10 items = 3 rows (4 + 4 + 2), so 1 row overflows the 2-row viewport.
        assert!(layout.max_scroll(10) > 0.0);
        assert_eq!(layout.navigate(1, 10, 0, 1), 5);
        assert_eq!(layout.navigate(5, 10, 0, 1), 9);
        assert_eq!(layout.navigate(9, 10, 1, 0), 9);

        let rect_item_5 = layout.cell_rect(5, 0.0);
        assert_eq!(
            layout.hit_test_item(rect_item_5.x() + 5.0, rect_item_5.y() + 5.0, 10, 0.0),
            Some(5)
        );
        let scrolled = layout.ensure_visible(9, 10, 0.0);
        assert!(scrolled > 0.0);
    }
}

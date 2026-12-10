use ruri_plugin_sdk::Settings;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn fit(self, area: Self) -> Self {
        let w = self.w.clamp(1, area.w);
        let h = self.h.clamp(1, area.h);
        Self {
            x: self.x.clamp(area.x, area.x + area.w - w),
            y: self.y.clamp(area.y, area.y + area.h - h),
            w,
            h,
        }
    }

    pub fn project(self, from: Self, to: Self) -> Self {
        let scale = |v, src, dst| (f64::from(v) * f64::from(dst) / f64::from(src)).round() as i32;
        Self {
            x: to.x + scale(self.x - from.x, from.w, to.w),
            y: to.y + scale(self.y - from.y, from.h, to.h),
            w: scale(self.w, from.w, to.w),
            h: scale(self.h, from.h, to.h),
        }
        .fit(to)
    }

    fn tile(self, gap: i32, [x, y, w, h]: [i32; 4]) -> Self {
        // A 24-unit grid supports centered thirds and quarters without rounding seams.
        let edge = |n, size| (size + gap) * n / 24;
        Self {
            x: self.x + edge(x, self.w),
            y: self.y + edge(y, self.h),
            w: edge(x + w, self.w) - edge(x, self.w) - gap,
            h: edge(y + h, self.h) - edge(y, self.h) - gap,
        }
        .fit(self)
    }
}

#[derive(Default)]
pub(crate) struct Options {
    gap: i32,
    edge: i32,
    cycle: bool,
    pub taskbar: bool,
}

impl Options {
    pub fn from_settings(settings: &Settings) -> Self {
        let gap = |id| {
            settings
                .get(id)
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(4)
                .clamp(0, 32)
        };
        let enabled = |id| settings.get(id).is_none_or(|v| v == "true");
        Self {
            gap: gap("gap"),
            edge: gap("edge"),
            cycle: enabled("cycle"),
            taskbar: enabled("taskbar"),
        }
    }

    pub fn place(&self, id: &str, screen: Rect, current: Rect) -> Option<Rect> {
        let edge = self.edge.min(screen.w.min(screen.h) / 4);
        let area = Rect {
            x: screen.x + edge,
            y: screen.y + edge,
            w: screen.w - 2 * edge,
            h: screen.h - 2 * edge,
        };
        let mut r = current.fit(area);
        match id {
            "center" => {
                r.x = area.x + (area.w - r.w) / 2;
                r.y = area.y + (area.h - r.h) / 2;
            }
            "move_left" => r.x = area.x,
            "move_right" => r.x = area.x + area.w - r.w,
            "move_top" => r.y = area.y,
            "move_bottom" => r.y = area.y + area.h - r.h,
            "maximize_height" => (r.y, r.h) = (area.y, area.h),
            "maximize_width" => (r.x, r.w) = (area.x, area.w),
            _ => {
                r = area.tile(self.gap, preset(id, 12)?);
                if self.cycle
                    && matches!(id, "left_half" | "right_half" | "top_half" | "bottom_half")
                {
                    let larger = area.tile(self.gap, preset(id, 16)?);
                    if current == r {
                        r = larger;
                    } else if current == larger {
                        r = area.tile(self.gap, preset(id, 8)?);
                    }
                }
            }
        }
        Some(r)
    }
}

fn preset(id: &str, size: i32) -> Option<[i32; 4]> {
    Some(match id {
        "left_half" => [0, 0, size, 24],
        "right_half" => [24 - size, 0, size, 24],
        "top_half" => [0, 0, 24, size],
        "bottom_half" => [0, 24 - size, 24, size],
        "almost" => [1, 1, 22, 22],
        "reasonable" => [3, 3, 18, 18],
        "top_left_quarter" => [0, 0, 12, 12],
        "top_right_quarter" => [12, 0, 12, 12],
        "bottom_left_quarter" => [0, 12, 12, 12],
        "bottom_right_quarter" => [12, 12, 12, 12],
        "top_left_sixth" => [0, 0, 8, 12],
        "top_center_sixth" => [8, 0, 8, 12],
        "top_right_sixth" => [16, 0, 8, 12],
        "bottom_left_sixth" => [0, 12, 8, 12],
        "bottom_center_sixth" => [8, 12, 8, 12],
        "bottom_right_sixth" => [16, 12, 8, 12],
        "top_center_two_thirds" => [4, 0, 16, 12],
        "bottom_center_two_thirds" => [4, 12, 16, 12],
        "center_half" => [6, 0, 12, 24],
        "center_third" => [8, 0, 8, 24],
        "center_two_thirds" => [4, 0, 16, 24],
        "center_three_fourths" => [3, 0, 18, 24],
        "first_fourth" => [0, 0, 6, 24],
        "second_fourth" => [6, 0, 6, 24],
        "third_fourth" => [12, 0, 6, 24],
        "last_fourth" => [18, 0, 6, 24],
        "first_three_fourths" => [0, 0, 18, 24],
        "last_three_fourths" => [6, 0, 18, 24],
        "first_third" => [0, 0, 8, 24],
        "last_third" => [16, 0, 8, 24],
        "first_two_thirds" => [0, 0, 16, 24],
        "last_two_thirds" => [8, 0, 16, 24],
        "top_third" => [0, 0, 24, 8],
        "middle_third" => [0, 8, 24, 8],
        "bottom_third" => [0, 16, 24, 8],
        "top_two_thirds" => [0, 0, 24, 16],
        "bottom_two_thirds" => [0, 8, 24, 16],
        "top_three_fourths" => [0, 0, 24, 18],
        "bottom_three_fourths" => [0, 6, 24, 18],
        "top_first_fourth" => [0, 0, 24, 6],
        "top_second_fourth" => [0, 6, 24, 6],
        "top_third_fourth" => [0, 12, 24, 6],
        "top_last_fourth" => [0, 18, 24, 6],
        _ => return None,
    })
}

#[cfg(test)]
#[path = "../tests/geometry/mod.rs"]
mod tests;

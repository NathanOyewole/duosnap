#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn union(a: Rect, b: Rect) -> Rect {
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        let right = a.right().max(b.right());
        let bottom = a.bottom().max(b.bottom());
        Rect { x, y, w: right - x, h: bottom - y }
    }

    pub fn size_changed(&self, last: Rect) -> bool {
        (self.w - last.w).abs() > 1 || (self.h - last.h).abs() > 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Left,
    Right,
    Top,
    Bottom,
}

pub fn complementary(a: Slot, b: Slot) -> bool {
    matches!(
        (a, b),
        (Slot::Left, Slot::Right)
            | (Slot::Right, Slot::Left)
            | (Slot::Top, Slot::Bottom)
            | (Slot::Bottom, Slot::Top)
    )
}

pub fn half(work: Rect, slot: Slot) -> Rect {
    match slot {
        Slot::Left => Rect { x: work.x, y: work.y, w: work.w / 2, h: work.h },
        Slot::Right => {
            let w = work.w - work.w / 2;
            Rect { x: work.x + work.w / 2, y: work.y, w, h: work.h }
        }
        Slot::Top => Rect { x: work.x, y: work.y, w: work.w, h: work.h / 2 },
        Slot::Bottom => {
            let h = work.h - work.h / 2;
            Rect { x: work.x, y: work.y + work.h / 2, w: work.w, h }
        }
    }
}

pub fn split(work: Rect, ratio: f64, vertical: bool) -> (Rect, Rect) {
    let ratio = ratio.clamp(0.1, 0.9);
    if vertical {
        let h = (work.h as f64 * ratio).round() as i32;
        (
            Rect { x: work.x, y: work.y, w: work.w, h },
            Rect { x: work.x, y: work.y + h, w: work.w, h: work.h - h },
        )
    } else {
        let w = (work.w as f64 * ratio).round() as i32;
        (
            Rect { x: work.x, y: work.y, w, h: work.h },
            Rect { x: work.x + w, y: work.y, w: work.w - w, h: work.h },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect { x: 100, y: 50, w: 1920, h: 1080 };

    #[test]
    fn horizontal_halves_cover_work_area() {
        let left = half(WORK, Slot::Left);
        let right = half(WORK, Slot::Right);
        assert_eq!(left.right(), right.x);
        assert_eq!(left.w + right.w, WORK.w);
        assert_eq!(left.h, WORK.h);
        assert_eq!(right.h, WORK.h);
    }

    #[test]
    fn vertical_halves_cover_work_area() {
        let top = half(WORK, Slot::Top);
        let bottom = half(WORK, Slot::Bottom);
        assert_eq!(top.bottom(), bottom.y);
        assert_eq!(top.h + bottom.h, WORK.h);
        assert_eq!(top.w, WORK.w);
    }

    #[test]
    fn split_horizontal_covers_work_area() {
        for ratio in [0.5, 0.62, 0.35] {
            let (a, b) = split(WORK, ratio, false);
            assert_eq!(a.right(), b.x);
            assert_eq!(a.w + b.w, WORK.w);
            assert_eq!(Rect::union(a, b), WORK);
        }
    }

    #[test]
    fn split_vertical_covers_work_area() {
        for ratio in [0.5, 0.7, 0.3] {
            let (a, b) = split(WORK, ratio, true);
            assert_eq!(a.bottom(), b.y);
            assert_eq!(a.h + b.h, WORK.h);
            assert_eq!(Rect::union(a, b), WORK);
        }
    }

    #[test]
    fn ratio_is_clamped_so_both_panes_stay_positive() {
        for ratio in [-2.0, 0.0, 1.0, 9.0] {
            let (a, b) = split(WORK, ratio, false);
            assert!(a.w > 0 && b.w > 0);
            assert_eq!(a.w + b.w, WORK.w);
        }
    }

    #[test]
    fn size_change_ignores_pure_moves() {
        let a = Rect { x: 0, y: 0, w: 960, h: 1080 };
        assert!(!a.size_changed(Rect { x: 400, y: 30, w: 960, h: 1080 }));
        assert!(a.size_changed(Rect { x: 0, y: 0, w: 900, h: 1080 }));
    }

    #[test]
    fn only_opposite_slots_pair() {
        assert!(complementary(Slot::Left, Slot::Right));
        assert!(complementary(Slot::Bottom, Slot::Top));
        assert!(!complementary(Slot::Left, Slot::Left));
        assert!(!complementary(Slot::Left, Slot::Top));
    }
}

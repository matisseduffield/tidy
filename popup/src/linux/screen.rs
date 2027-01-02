//! Where the popup goes on Linux: the same rules as beside Windows' own bar. What's known of the screens comes from `desk`.

pub const GAP: f32 = 8.0;

/// Named as on Windows, as the same code asks for both.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RECT { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }

pub struct Screen {
    pub work: RECT,
    pub whole: RECT,
    pub gap: i32,
    pub room: i32,
}

/// Where the popup's middle is, the edge it keeps when its size changes, and whether it hangs down from that or stands on it.
#[derive(Debug, PartialEq)]
pub struct Aim {
    pub x: i32,
    pub middle: bool,
    pub edge: i32,
    pub hangs: bool,
}

impl Screen {
    pub fn bar(&self, y: i32) -> (i32, bool) {
        let Self { work, whole, gap, .. } = *self;
        let (over, under) = (work.top > whole.top, work.bottom < whole.bottom);
        let high = y < (whole.top + whole.bottom) / 2;
        // A bar that hides itself, or none that says so: the half that was clicked.
        let hangs = if over == under { high } else { over };
        (if hangs { work.top + gap } else { work.bottom - gap }, hangs)
    }

    /// If nothing is known of the icon, at the end where bars have theirs.
    pub fn aim(&self, icon: Option<(i32, i32)>) -> Aim {
        let (x, y) = icon.unwrap_or((self.work.right, self.whole.bottom));
        let (edge, hangs) = self.bar(y);
        Aim { x, middle: true, edge, hangs }
    }

    /// Beside a spot, such as the mouse: under it if there's room for what's wanted, or where there's more.
    pub fn aim_beside(&self, (x, y): (i32, i32), high: i32) -> Aim {
        let (under, over) = (self.work.bottom - self.gap - y - self.gap, y - self.gap - self.work.top - self.gap);
        let hangs = under >= high || under >= over;
        Aim { x: x - 2 * self.gap, middle: false, edge: if hangs { y + self.gap } else { y - self.gap }, hangs }
    }

    /// The corner of a window of this size, shadow included. Whatever happens, all of the popup has to be in view.
    pub fn put(&self, aim: &Aim, (w, h): (i32, i32)) -> (i32, i32) {
        let Self { work, gap, room, .. } = *self;
        let (seen_w, seen_h) = (w - 2 * room, h - 2 * room);
        let left = if aim.middle { aim.x - seen_w / 2 } else { aim.x };
        let x = left.min(work.right - seen_w - gap).max(work.left + gap);
        let y = if aim.hangs { aim.edge } else { aim.edge - seen_h };
        (x - room, y.min(work.bottom - seen_h).max(work.top) - room)
    }

    /// How high the popup can be there without covering the bar.
    pub fn free(&self, aim: &Aim) -> i32 {
        let Self { work, gap, .. } = *self;
        let most = work.bottom - work.top - 2 * gap;
        if aim.hangs { most.min(work.bottom - gap - aim.edge) } else { most.min(aim.edge - work.top - gap) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(top: i32, bottom: i32) -> Screen {
        Screen { work: RECT { left: 0, top, right: 1920, bottom }, whole: RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, gap: 8, room: 28 }
    }

    #[test]
    fn it_goes_against_the_bar_its_icon_is_in() {
        let size = (304 + 56, 400 + 56);
        let put = |screen: &Screen, icon| screen.put(&screen.aim(icon), size);
        assert_eq!(put(&screen(0, 1040), Some((1700, 1060))), (1548 - 28, 632 - 28));
        assert_eq!(put(&screen(30, 1080), Some((1900, 10))), (1608 - 28, 38 - 28));
        // Opened with the keys before anyone pressed the icon.
        assert_eq!(put(&screen(30, 1080), None), (1608 - 28, 38 - 28));
        assert_eq!(put(&screen(0, 1040), None), (1608 - 28, 632 - 28));
        // Gnome has a bar at the top, and some have a dock below as well.
        assert!(screen(30, 1000).aim(Some((1800, 10))).hangs && !screen(30, 1000).aim(Some((1800, 1060))).hangs);
        // At the mouse: under it, or over it where that's too low.
        let low = screen(0, 1040);
        assert_eq!((low.put(&low.aim_beside((500, 200), 400), size), low.put(&low.aim_beside((500, 900), 400), size)), ((484 - 28, 208 - 28), (484 - 28, 492 - 28)));
        assert_eq!(screen(30, 1080).free(&screen(30, 1080).aim(None)), 1034);
    }
}

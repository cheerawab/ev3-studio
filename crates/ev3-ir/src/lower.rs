//! `screen.image(name, x, y)` as plain drawing commands: the black pixels of the picture are
//! covered with as few filled rectangles as a simple scan finds (a run of one row, joined with
//! the same run in the rows below). The compiler and the EV3-G export both start from this, so
//! the brick and the simulator never need to know what a picture is.

use crate::*;
use std::collections::HashMap;

/// Rectangles (x, y, w, h) that cover exactly the black pixels.
pub fn rectangles(width: u32, height: u32, pixels: &[bool]) -> Vec<(u32, u32, u32, u32)> {
    let (w, h) = (width as usize, height as usize);
    let mut done = vec![];
    // runs open since row y0: (x, len) -> y0
    let mut open: HashMap<(usize, usize), usize> = HashMap::new();
    for y in 0..=h {
        let mut now: Vec<(usize, usize)> = vec![];
        if y < h {
            let row = &pixels[y * w..(y + 1) * w];
            let mut x = 0;
            while x < w {
                if row[x] {
                    let s = x;
                    while x < w && row[x] {
                        x += 1;
                    }
                    now.push((s, x - s));
                } else {
                    x += 1;
                }
            }
        }
        let closed: Vec<(usize, usize)> = open.keys().filter(|k| !now.contains(k)).copied().collect();
        for k in closed {
            let y0 = open.remove(&k).unwrap();
            done.push((k.0 as u32, y0 as u32, k.1 as u32, (y - y0) as u32));
        }
        for k in now {
            open.entry(k).or_insert(y);
        }
    }
    done.sort_by_key(|r| (r.1, r.0));
    done
}

fn shifted(e: &Expr, by: u32) -> Expr {
    if by == 0 {
        return e.clone();
    }
    if let Some(v) = e.as_number() {
        return Expr::num(v + by as f64);
    }
    Expr::new(ExprKind::Binary { op: BinOp::Add, lhs: Box::new(e.clone()), rhs: Box::new(Expr::num(by as f64)) })
}

fn lower_body(images: &[ImageDecl], body: &mut Vec<Stmt>) {
    let old = std::mem::take(body);
    for mut s in old {
        match &mut s.kind {
            StmtKind::If { then_body, else_body, .. } => {
                lower_body(images, then_body);
                lower_body(images, else_body);
            }
            StmtKind::Repeat { body, .. } | StmtKind::Forever { body } | StmtKind::While { body, .. } | StmtKind::RepeatUntil { body, .. } => lower_body(images, body),
            StmtKind::Screen(ScreenCmd::Image { name, x, y, invert }) => {
                if let Some(im) = images.iter().find(|i| &i.name == name) {
                    if let Some(px) = im.pixels() {
                        for (rx, ry, rw, rh) in rectangles(im.width, im.height, &px) {
                            body.push(Stmt::new(StmtKind::Screen(ScreenCmd::Rect {
                                x: shifted(x, rx),
                                y: shifted(y, ry),
                                w: Expr::num(rw as f64),
                                h: Expr::num(rh as f64),
                                style: DrawStyle { invert: *invert, fill: true },
                            })));
                        }
                    }
                }
                continue;
            }
            _ => {}
        }
        body.push(s);
    }
}

/// Replaces every `screen.image` by filled rectangles and drops the picture declarations.
pub fn lower_images(p: &mut Program) {
    let images = std::mem::take(&mut p.images);
    if images.is_empty() {
        // (a `screen.image` of an unknown picture is an error the checker reports)
        return;
    }
    for f in &mut p.functions {
        lower_body(&images, &mut f.body);
    }
    for t in &mut p.threads {
        lower_body(&images, &mut t.body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_covered_exactly() {
        // 4 x 3:  .##.  /  .##.  /  #..#
        let px: Vec<bool> = "·##··##·#··#".chars().map(|c| c == '#').collect();
        let data = ImageDecl::encode(&px);
        assert_eq!(data, "1,2,2,2,1,1,2,1");
        let im = ImageDecl::from_literal("a", &format!("4x3:{data}")).unwrap();
        assert_eq!(im.pixels().unwrap(), px);
        let rs = rectangles(4, 3, &px);
        assert_eq!(rs, vec![(1, 0, 2, 2), (0, 2, 1, 1), (3, 2, 1, 1)]);
        let mut cover = vec![false; 12];
        for (x, y, w, h) in rs {
            for yy in y..y + h {
                for xx in x..x + w {
                    assert!(!cover[(yy * 4 + xx) as usize], "no pixel twice");
                    cover[(yy * 4 + xx) as usize] = true;
                }
            }
        }
        assert_eq!(cover, px);
        // data that does not fit
        assert!(ImageDecl::from_literal("a", "4x3:1,2").unwrap().pixels().is_none());
    }
}

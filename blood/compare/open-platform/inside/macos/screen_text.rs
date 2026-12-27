pub fn password_manager(bundle: &str, name: &str) -> bool {
    is_password_manager(bundle, name)
}

/// In which order the children are read, and which of them from their end.
pub fn order(count: usize, from: Option<usize>) -> Vec<(u64, bool)> {
    let children: Vec<_> = (0..count)
        // SAFETY: Any number is fine. Nothing is asked of these apps.
        .map(|i| unsafe { AXUIElement::new_application(i as libc::pid_t + 1) })
        .collect();
    nearest_first(&children, from)
        .map(|(child, order)| (ax::element_pid(child).unwrap() as u64 - 1, matches!(order, Order::Up)))
        .collect()
}

pub fn both(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let rect = |r: [f64; 4]| CGRect {
        origin: CGPoint { x: r[0], y: r[1] },
        size: CGSize { width: r[2], height: r[3] },
    };
    overlap(rect(a), rect(b)).map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height])
}

/// The pieces that are left of `texts`, and how many characters they have.
pub fn taken(texts: &[String]) -> (Vec<String>, u64) {
    let mut walk = Walk::new(Instant::now());
    for text in texts {
        walk.take(text);
    }
    (walk.pieces, walk.chars as u64)
}

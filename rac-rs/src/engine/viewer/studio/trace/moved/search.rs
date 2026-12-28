//! The first containing object in the input list owns a triangle. Build
//! a spatial tree over the world boxes Cell::holds already tests. A node
//! may reject a triangle only when no descendant can contain all corners.
//! The original predicate and the smallest input index break all ties.
use super::{Arc, Cell};

struct Item<'a> {
    order: usize,
    cell: &'a Cell,
}
struct Node {
    lo: [f32; 3],
    hi: [f32; 3],
    earliest: usize,
    begin: usize,
    end: usize,
    right: usize,
}
pub(super) struct Search<'a> {
    items: Vec<Item<'a>>,
    nodes: Vec<Node>,
}

impl<'a> Search<'a> {
    pub(super) fn build(wanted: &'a [(usize,Arc<Vec<Cell>>)]) -> Option<Self> {
        if wanted.len()<12 || crate::devtune::f32("room_boxes", 0.) <= 0.5 {
            return None;
        }
        let mut items = Vec::new();
        for (order, (_, cells)) in wanted.iter().enumerate() {
            for cell in &**cells {
                if !cell.world.iter().flatten().all(|v| v.is_finite()) { return None; }
                items.push(Item { order, cell });
            }
        }
        let n = items.len();
        if n == 0 { return None; }
        let mut out = Self { items, nodes: Vec::with_capacity(n/2 + 1) };
        out.split(0, n);
        Some(out)
    }

    fn split(&mut self, begin: usize, end: usize) -> usize {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut earliest = usize::MAX;
        for i in &self.items[begin..end] {
            for k in 0..3 {
                lo[k] = lo[k].min(i.cell.world[0][k]);
                hi[k] = hi[k].max(i.cell.world[1][k]);
            }
            earliest = earliest.min(i.order);
        }
        let here = self.nodes.len();
        self.nodes.push(Node { lo, hi, earliest, begin, end, right: 0 });
        if end - begin > 6 {
            let axis = (0..3).max_by(|&a,&b| (hi[a]-lo[a]).total_cmp(&(hi[b]-lo[b]))).unwrap();
            let mid = begin + (end-begin)/2;
            let position = |item:&Item<'_>| item.cell.world[0][axis] + item.cell.world[1][axis];
            self.items[begin..end].select_nth_unstable_by(mid-begin, |a,b| {
                position(a).total_cmp(&position(b)).then(a.order.cmp(&b.order))
            });
            self.split(begin, mid);
            let right = self.split(mid, end);
            self.nodes[here].right = right;
        }
        here
    }

    pub(super) fn lookup(&self, tri: &[[f32;3];3]) -> Option<usize> {
        let lo = std::array::from_fn(|k| tri[0][k].min(tri[1][k]).min(tri[2][k]));
        let hi = std::array::from_fn(|k| tri[0][k].max(tri[1][k]).max(tri[2][k]));
        let first = self.visit(0, &lo, &hi, tri, usize::MAX);
        (first != usize::MAX).then_some(first)
    }

    fn visit(&self, at:usize, lo:&[f32;3], hi:&[f32;3], tri:&[[f32;3];3], mut first:usize) -> usize {
        let node = &self.nodes[at];
        if node.earliest >= first || (0..3).any(|k| lo[k]<node.lo[k] || hi[k]>node.hi[k]) {
            return first;
        }
        if node.right == 0 {
            for i in &self.items[node.begin..node.end] {
                if i.order < first && tri.iter().all(|&p| i.cell.holds(p)) {
                    first = i.order;
                }
            }
        } else {
            let (mut a, mut b) = (at+1, node.right);
            if self.nodes[b].earliest < self.nodes[a].earliest { std::mem::swap(&mut a,&mut b); }
            first = self.visit(a, lo, hi, tri, first);
            first = self.visit(b, lo, hi, tri, first);
        }
        first
    }
}

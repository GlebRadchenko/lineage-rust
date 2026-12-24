use glam::Vec3;
use rustc_hash::FxHashMap;

/// World units on a side of a cell.
const CELL: f32 = 512.0;
/// An entry over more cells than this is in no cell and every query returns it.
const MAX_CELLS: i64 = 64;

/// Numbered bounds in square cells of the XY plane.
#[derive(Default)]
pub struct Grid {
    cells: FxHashMap<[i32; 2], Vec<usize>>,
    everywhere: Vec<usize>,
    len: usize,
}

impl Grid {
    /// `index` is the number of the entry, counted from zero. Without bounds, every query returns it.
    pub fn insert(&mut self, index: usize, bounds: Option<(Vec3, Vec3)>) {
        self.len = self.len.max(index + 1);
        match bounds.map(|(low, high)| cells(low, high)) {
            Some(range) if (1..=MAX_CELLS).contains(&count(range)) => {
                for x in range[0][0]..=range[1][0] {
                    for y in range[0][1]..=range[1][1] {
                        self.cells.entry([x, y]).or_default().push(index);
                    }
                }
            }
            _ => self.everywhere.push(index),
        }
    }

    /// Adds every entry whose bounds may touch the box. An entry can be added more than once.
    pub fn query(&self, low: Vec3, high: Vec3, found: &mut Vec<usize>) {
        let range = cells(low, high);
        if count(range) > self.cells.len() as i64 {
            found.extend(0..self.len);
            return;
        }
        found.extend_from_slice(&self.everywhere);
        for x in range[0][0]..=range[1][0] {
            for y in range[0][1]..=range[1][1] {
                found.extend(self.cells.get(&[x, y]).into_iter().flatten());
            }
        }
    }
}

fn cells(low: Vec3, high: Vec3) -> [[i32; 2]; 2] {
    [low, high].map(|corner| [corner.x, corner.y].map(|value| (value / CELL).floor() as i32))
}

fn count([low, high]: [[i32; 2]; 2]) -> i64 {
    let side = |axis: usize| (i64::from(high[axis]) - i64::from(low[axis]) + 1).max(0);
    side(0).saturating_mul(side(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_finds_every_entry_that_a_scan_finds() {
        let mut seed = 1_u32;
        let mut random = |limit: f32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 * limit
        };
        let mut bounds = |side: f32| {
            let low = Vec3::new(random(16000.0) - 8000.0, random(16000.0) - 8000.0, random(4000.0));
            (low, low + Vec3::new(random(side), random(side), random(side)))
        };
        let mut entries: Vec<_> = (0..500).map(|index| bounds(if index % 50 == 0 { 9000.0 } else { 900.0 })).collect();
        // On the border of two cells.
        entries.push((Vec3::splat(-512.0), Vec3::splat(512.0)));
        let mut grid = Grid::default();
        entries.iter().enumerate().for_each(|(index, &entry)| grid.insert(index, Some(entry)));
        grid.insert(entries.len(), None);
        let mut queries: Vec<_> = (0..300).map(|index| bounds(if index % 30 == 0 { 30000.0 } else { 1200.0 })).collect();
        queries.extend([(Vec3::splat(512.0), Vec3::splat(512.0)), (Vec3::splat(-513.0), Vec3::splat(-512.0))]);
        let mut smaller = 0;
        for (low, high) in queries {
            let mut found = Vec::new();
            grid.query(low, high, &mut found);
            for (index, entry) in entries.iter().enumerate() {
                let touches = low.cmple(entry.1).all() && high.cmpge(entry.0).all();
                assert!(!touches || found.contains(&index), "{low} {high} {index}");
            }
            assert!(found.contains(&entries.len()));
            smaller += usize::from(found.len() < entries.len() / 10);
        }
        assert!(smaller > 200, "{smaller}");
    }
}
